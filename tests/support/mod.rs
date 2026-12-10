//! Shared harness: a real in-process `openoxide-host` that dials the panel's tunnel listener.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use app::models::Server;
use app::services::agent::grpc;
use host_runner::capabilities::exec::Policy;
use host_runner::modules::ModuleStore;
use host_runner::sandbox::{Sandbox, SandboxConfig};
use host_runner::service::{HostConfig, HostService};
use host_runner::tunnel::{self, TunnelConfig, TunnelMtls};
use laravel::context::Context;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

pub async fn eventually<F, Fut>(what: &str, mut check: F)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = bool>,
{
    for _ in 0..200 {
        if check().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timed out waiting for: {what}");
}

/// Opens the panel's tunnel listener, as a web process does on `OPENOXIDE_TUNNEL_LISTEN`.
pub async fn tunnel_listener() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let context = Context::current().expect("tests run inside the application");
    tokio::spawn(context.scope(grpc::serve_tunnels(listener)));
    address
}

/// Starts a host on its own runtime (as a separate machine would); sending on the returned
/// channel — or dropping it — powers it off.
pub fn spawn_host(panel_addr: String, token: String, instance: &str, config: HostConfig) -> oneshot::Sender<()> {
    spawn_host_with(panel_addr, token, instance, config, None)
}

/// Like [`spawn_host`], dialing over TLS pinned to a private CA when `mtls` is given.
pub fn spawn_host_with(
    panel_addr: String,
    token: String,
    instance: &str,
    config: HostConfig,
    mtls: Option<TunnelMtls>,
) -> oneshot::Sender<()> {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = Sandbox::new(SandboxConfig {
        policy: Policy::default(),
        ..Default::default()
    })
    .unwrap();
    let store = ModuleStore::open(dir.path().join("modules"), sandbox.clone()).unwrap();
    let svc = Arc::new(HostService::new(
        store,
        sandbox,
        HostConfig {
            instance_id: instance.to_string(),
            ..config
        },
    ));
    let (power_off, powered) = oneshot::channel::<()>();
    let cfg = TunnelConfig {
        panel_addr,
        token,
        instance_id: instance.to_string(),
        tls: mtls.is_some(),
        mtls,
    };
    std::thread::spawn(move || {
        let _keep = dir;
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(tunnel::run(cfg, svc, async {
            let _ = powered.await;
        }));
    });
    power_off
}

pub async fn wait_until_live(server_id: u64) -> Server {
    eventually("host_runner connected", || async move {
        Server::find(server_id)
            .await
            .unwrap()
            .is_some_and(|s| grpc::is_grpc_live(&s))
    })
    .await;
    Server::query().find_or_fail(server_id).await.unwrap()
}

/// Opens a tunnel listener that demands client certificates signed by the CA, as production does.
pub async fn mtls_tunnel_listener(acceptor: agent_grpc::tls::TunnelAcceptor) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let context = Context::current().expect("tests run inside the application");
    tokio::spawn(context.scope(grpc::serve_tunnels_with(listener, Some(acceptor))));
    address
}
