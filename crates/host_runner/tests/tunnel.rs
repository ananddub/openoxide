//! Dial-out tunnel: the host connects to the "panel", which then drives it as a gRPC client.
mod common;
use agent_grpc::client::{Client, read_hello};
use agent_grpc::v1::*;
use common::*;
use host_runner::modules::sha256_hex;
use host_runner::service::{HostConfig, HostService};
use host_runner::tunnel::{self, TunnelConfig};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpListener;

async fn start_service() -> (Arc<HostService>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = sandbox(64 << 20, dir.path());
    let store = host_runner::modules::ModuleStore::open(dir.path().join("m"), sandbox.clone()).unwrap();
    let config = HostConfig {
        instance_id: "vagrant-1".into(),
        upload_roots: vec![dir.path().to_path_buf()],
        ..Default::default()
    };
    (Arc::new(HostService::new(store, sandbox, config)), dir)
}

async fn accept_tunnel(listener: &TcpListener, expect_token: &str) -> Client {
    let (stream, _) = listener.accept().await.unwrap();
    let hello = read_hello(stream).await.unwrap();
    assert_eq!(hello.instance_id, "vagrant-1");
    assert_eq!(hello.token, expect_token);
    hello.accept().await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn host_dials_out_and_the_panel_drives_every_rpc_over_that_link() {
    let (svc, _dir) = start_service().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let cfg = TunnelConfig {
        panel_addr: listener.local_addr().unwrap().to_string(),
        token: "7.s3cret".into(),
        instance_id: "vagrant-1".into(),
        tls: false,
        mtls: None,
    };
    let task = tokio::spawn(tunnel::run(cfg, svc.clone(), std::future::pending()));

    let mut panel = accept_tunnel(&listener, "7.s3cret").await;
    let info = panel
        .get_agent_info(AgentInfoRequest::default())
        .await
        .unwrap()
        .into_inner();
    assert_eq!(info.instance_id, "vagrant-1");

    // Module push + generic Invoke go through the tunnel like any direct call.
    let wasm = echo_guest("through the tunnel");
    let ack = panel
        .push_module(tokio_stream::iter([ModuleChunk {
            name: "echo".into(),
            version: "1".into(),
            sha256: sha256_hex(&wasm),
            total_size: wasm.len() as u64,
            data: wasm,
            activate: true,
        }]))
        .await
        .unwrap()
        .into_inner();
    assert_eq!(ack.status, ModuleStatus::Loaded as i32);
    let mut s = panel
        .invoke(InvokeRequest {
            module: "echo".into(),
            action: "x".into(),
            ..Default::default()
        })
        .await
        .unwrap()
        .into_inner();
    let last = tokio_stream::StreamExt::next(&mut s).await.unwrap().unwrap();
    assert_eq!(last.kind, InvokeChunkKind::InvokeChunkResult as i32);
    assert_eq!(last.data, b"through the tunnel");

    // Link cut (NAT reboot, VPN flap): the host redials by itself, with a fresh session.
    drop(s);
    drop(panel);
    let cut = Instant::now();
    let mut again = tokio::time::timeout(Duration::from_secs(8), accept_tunnel(&listener, "7.s3cret"))
        .await
        .expect("host never redialed");
    assert!(
        cut.elapsed() < Duration::from_secs(4),
        "backoff too slow: {:?}",
        cut.elapsed()
    );
    let info = again
        .get_agent_info(AgentInfoRequest::default())
        .await
        .unwrap()
        .into_inner();
    assert_eq!(info.modules[0].name, "echo", "loaded modules survive reconnects");
    task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn rejected_or_unreachable_panels_are_retried_not_fatal() {
    let (svc, _dir) = start_service().await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let cfg = TunnelConfig {
        panel_addr: addr,
        token: "bad".into(),
        instance_id: "vagrant-1".into(),
        tls: false,
        mtls: None,
    };
    let task = tokio::spawn(tunnel::run(cfg, svc, std::future::pending()));
    // First attempt: panel says no. The host must come back.
    let (stream, _) = listener.accept().await.unwrap();
    read_hello(stream).await.unwrap().reject("bad token").await;
    let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(read_hello(stream).await.unwrap().token, "bad");
    task.abort();
}
