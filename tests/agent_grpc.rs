//! The panel talks gRPC to a real in-process `host_runner` that dialed out through the tunnel
//! listener, exactly as a host behind NAT would; SSH is the fallback once that link is gone.

mod support;

use std::time::Duration;

use app::models::{AgentCommand, AgentCommandStatus, AgentModule, AgentStatus, Server, ServerTransport, User};
use app::services::agent::AgentRegistry;
use app::services::agent::commands::CommandKind;
use app::services::agent::grpc::{self, InvokePayload};
use app::services::server_executor::{Route, ServerExecutor, route};
use host_runner::service::HostConfig;
use laravel::context::Context;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use sha2::{Digest, Sha256};
use support::{eventually, spawn_host, tunnel_listener, wait_until_live};
use tokio::net::TcpListener;

fn echo_wasm(text: &str) -> Vec<u8> {
    wat::parse_str(format!(
        r#"(module
        (import "oxide" "respond" (func $respond (param i32 i32)))
        (memory (export "memory") 1)
        (data (i32.const 0) "{text}")
        (func (export "alloc") (param i32) (result i32) (i32.const 1024))
        (func (export "handle") (param i32 i32 i32 i32) (result i32)
          (call $respond (i32.const 0) (i32.const {})) (i32.const 0)))"#,
        text.len()
    ))
    .unwrap()
}

async fn command_status(id: u64) -> AgentCommand {
    AgentCommand::query().find_or_fail(id).await.unwrap()
}

#[laravel::test]
async fn tunneled_host_runner_serves_the_mailbox_and_ssh_takes_over_when_it_drops(
    _app: Application,
) -> laravel::Result<()> {
    let user = create!(User {
        name: "Grpc Owner",
        email: "grpc-owner@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "vagrant",
        host: "192.168.56.10",
        agent_token: Some("s3cret"),
    })
    .await?;
    update!(server {
        transport: ServerTransport::Auto
    })
    .await?;

    let panel_addr = tunnel_listener().await;
    let power_off = spawn_host(
        panel_addr,
        format!("{}.s3cret", server.id),
        "vagrant-1",
        HostConfig::default(),
    );

    let sid = server.id;
    wait_until_live(sid).await;
    let server = Server::query().find_or_fail(sid).await?;
    assert_eq!(server.agent_instance_id.as_deref(), Some("vagrant-1"));
    assert_eq!(
        route(&server),
        Ok(Route::Grpc),
        "a live host_runner carries deployments"
    );

    // `exec` rows (what `ServerExecutor` queues when this process holds no link) run over ExecTask.
    let payload = serde_json::to_string(&CommandKind::Exec {
        program: "test".into(),
        args: vec!["-d".into(), "/tmp".into()],
        stdin: None,
    })?;
    let exec = create!(AgentCommand {
        server_id: sid,
        kind: "exec",
        payload: payload.as_str(),
    })
    .await?;
    let id = exec.id;
    eventually("exec command finished", || async move {
        command_status(id).await.status.is_finished()
    })
    .await;
    let done = command_status(id).await;
    assert_eq!((done.status, done.exit_code), (AgentCommandStatus::Succeeded, Some(0)));

    // A refused program is reported as a failure, not a hang.
    let denied = serde_json::to_string(&CommandKind::Exec {
        program: "rm".into(),
        args: vec!["-rf".into(), "/".into()],
        stdin: None,
    })?;
    let rm = create!(AgentCommand {
        server_id: sid,
        kind: "exec",
        payload: denied.as_str(),
    })
    .await?;
    let id = rm.id;
    eventually("denied command finished", || async move {
        command_status(id).await.status.is_finished()
    })
    .await;
    assert_eq!(command_status(id).await.status, AgentCommandStatus::Failed);

    // PushModule through the registry's client, then a mailbox `invoke` on the new module.
    let registry = laravel::resolve::<AgentRegistry>().await?;
    let mut client = registry.grpc_client(sid).expect("registered gRPC client");
    let wasm = echo_wasm("hello from wasm");
    let sha: String = Sha256::digest(&wasm).iter().map(|b| format!("{b:02x}")).collect();
    let module = create!(AgentModule {
        name: "echo",
        version: "1.0.0",
        sha256: sha.as_str(),
        size: i64::try_from(wasm.len()).unwrap(),
        storage_path: "agent/modules/echo/1.0.0.wasm",
    })
    .await?;
    let detail = grpc::push_module(&mut client, &module, wasm)
        .await
        .expect("module pushed");
    assert!(detail.contains("Loaded echo 1.0.0"), "{detail}");

    let payload = serde_json::to_string(&InvokePayload {
        module: "echo".into(),
        action: "anything".into(),
        payload: String::new(),
        timeout_ms: 0,
    })?;
    let invoke = create!(AgentCommand {
        server_id: sid,
        kind: grpc::KIND_INVOKE,
        payload: payload.as_str(),
    })
    .await?;
    let id = invoke.id;
    eventually("invoke command finished", || async move {
        command_status(id).await.status.is_finished()
    })
    .await;
    let done = command_status(id).await;
    assert_eq!(done.status, AgentCommandStatus::Succeeded, "{:?}", done.output);
    assert_eq!(done.output.as_deref(), Some("hello from wasm"));

    // The host disappears (VM halted, tunnel cut): the panel notices and deployments fall back to SSH.
    let _ = power_off.send(());
    eventually("session closed", || async move {
        Server::find(sid)
            .await
            .unwrap()
            .is_some_and(|s| s.agent_status == AgentStatus::Disconnected)
    })
    .await;
    let server = Server::query().find_or_fail(sid).await?;
    assert_eq!(route(&server), Ok(Route::Ssh), "SSH is the default fallback");
    assert!(ServerExecutor::new(&server).unwrap().route() == Route::Ssh);
    assert!(!registry.is_connected(sid));

    // A pinned `agent` transport refuses to silently use SSH.
    let mut pinned = server.clone();
    update!(pinned {
        transport: ServerTransport::Agent
    })
    .await?;
    assert!(route(&pinned).is_err());
    Ok(())
}

#[laravel::test]
async fn wrong_tunnel_tokens_are_turned_away(_app: Application) -> laravel::Result<()> {
    use agent_grpc::client::read_hello;
    use tokio::io::AsyncReadExt;
    use tokio::io::AsyncWriteExt;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let context = Context::current().expect("tests run inside the application");
    tokio::spawn(context.scope(grpc::serve_tunnels(listener)));
    let _ = read_hello::<tokio::net::TcpStream>; // keep the client helper linked for this module's imports

    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(agent_grpc::tunnel_hello("evil", "999.guess").as_bytes())
        .await
        .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    assert_eq!(answer, "ERR unauthorized\n");
    Ok(())
}

#[laravel::test]
async fn server_executor_uses_the_live_link_for_exec_upload_and_shell(_app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Executor Owner",
        email: "executor-owner@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "executor-node",
        host: "192.168.56.11",
        agent_token: Some("s3cret"),
    })
    .await?;

    let uploads = tempfile::tempdir().unwrap();
    let panel_addr = tunnel_listener().await;
    let _power = spawn_host(
        panel_addr,
        format!("{}.s3cret", server.id),
        "executor-1",
        HostConfig {
            allow_shell: true,
            upload_roots: vec![uploads.path().canonicalize().unwrap()],
            ..Default::default()
        },
    );
    let server = wait_until_live(server.id).await;

    let executor = ServerExecutor::new(&server).unwrap();
    assert_eq!(executor.route(), Route::Grpc);

    // exec: direct ExecTask through the in-process client, with real exit codes.
    let ok = executor
        .exec("test", &["-d", "/"], b"", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(ok.code, 0);
    let missing = executor
        .exec("test", &["-d", "/definitely/not/here"], b"", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(missing.code, 1);
    let denied = executor
        .exec("sh", &["-c", "id"], b"", Duration::from_secs(10))
        .await
        .unwrap_err();
    assert!(denied.contains("not allow-listed"), "{denied}");

    // upload: UploadFile writes inside the host's upload roots only.
    let target = uploads.path().canonicalize().unwrap().join("nested/hello.txt");
    executor
        .upload(target.to_str().unwrap(), b"hello host".to_vec())
        .await
        .unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"hello host");
    let escaped = executor
        .upload("/etc/openoxide-escape", b"x".to_vec())
        .await
        .unwrap_err();
    assert!(escaped.contains("outside the upload roots"), "{escaped}");

    // shell: input, output, resize and the exit code travel over the bidirectional stream.
    let shell = executor.shell(80, 24, Some("sh")).await.unwrap();
    assert_eq!(shell.transport(), "grpc");
    shell.write(b"echo grpc-shell-$((20+22))\n").await.unwrap();
    let mut seen = String::new();
    while !seen.contains("grpc-shell-42") {
        let chunk = tokio::time::timeout(Duration::from_secs(10), shell.read_next())
            .await
            .expect("shell output")
            .expect("shell still open");
        seen.push_str(&String::from_utf8_lossy(&chunk));
    }
    shell.resize(120, 40).await.unwrap();
    shell.write(b"exit 3\n").await.unwrap();
    while tokio::time::timeout(Duration::from_secs(10), shell.read_next())
        .await
        .expect("shell closes")
        .is_some()
    {}
    eventually("exit code recorded", || async { shell.exit_code() == Some(3) }).await;
    Ok(())
}

#[laravel::test]
async fn a_host_without_shell_access_falls_back_to_ssh_unless_pinned_to_the_agent(
    _app: Application,
) -> laravel::Result<()> {
    let user = create!(User {
        name: "Fallback Owner",
        email: "fallback-owner@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "locked-down",
        host: "192.168.56.12",
        agent_token: Some("s3cret"),
    })
    .await?;

    let panel_addr = tunnel_listener().await;
    let _power = spawn_host(
        panel_addr,
        format!("{}.s3cret", server.id),
        "locked-1",
        HostConfig::default(),
    );
    let mut server = wait_until_live(server.id).await;

    // Shell disabled on the host and no SSH key attached: the SSH fallback is attempted and says why it cannot run.
    let error = ServerExecutor::new(&server)
        .unwrap()
        .shell(80, 24, None)
        .await
        .err()
        .unwrap();
    assert!(error.contains("no SSH key attached for fallback"), "{error}");

    update!(server {
        transport: ServerTransport::Agent
    })
    .await?;
    let error = ServerExecutor::new(&server)
        .unwrap()
        .shell(80, 24, None)
        .await
        .err()
        .unwrap();
    assert!(error.contains("shell capability is disabled"), "{error}");
    Ok(())
}
