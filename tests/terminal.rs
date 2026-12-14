//! The browser terminal: `terminal::open_session` hands out a ticket, the terminal WebSocket pumps
//! a PTY that is the host's gRPC `Shell` when connected and an SSH PTY otherwise.

mod support;

use std::time::Duration;

use app::models::{Project, Server, ServerTransport, Service, SshKey, User};
use app::services::terminal;
use futures_util::{SinkExt, StreamExt};
use host_runner::service::HostConfig;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use support::{spawn_host, tunnel_listener, wait_until_live};
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{GenericImage, ImageExt};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn attach(ticket: &str, port: u16) -> Socket {
    let (socket, _) = connect_async(format!("ws://127.0.0.1:{port}/?ticket={ticket}"))
        .await
        .expect("terminal websocket");
    socket
}

/// Reads frames until `needle` shows up in the terminal output.
async fn read_until(socket: &mut Socket, needle: &str) -> String {
    let mut seen = String::new();
    while !seen.contains(needle) {
        let frame = tokio::time::timeout(Duration::from_secs(20), socket.next())
            .await
            .unwrap_or_else(|_| panic!("timed out waiting for `{needle}`; saw {seen:?}"))
            .unwrap_or_else(|| panic!("socket closed waiting for `{needle}`; saw {seen:?}"))
            .expect("frame");
        match frame {
            Message::Binary(bytes) => seen.push_str(&String::from_utf8_lossy(&bytes)),
            Message::Text(text) => seen.push_str(&text),
            _ => {}
        }
    }
    seen
}

/// What `id -un` prints for the test process: the user the host's own PTY runs as.
fn local_user() -> String {
    let out = std::process::Command::new("id").arg("-un").output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// One server, both transports: the connected host carries the terminal over gRPC `Shell`, and once
/// it powers off the very same call opens an SSH PTY (as `deploy`, which tells the two apart).
#[laravel::test]
async fn the_browser_terminal_uses_the_grpc_shell_and_falls_back_to_ssh_when_the_host_is_offline(
    app: Application,
) -> laravel::Result<()> {
    let user = create!(User {
        name: "Terminal Owner",
        email: "terminal-both@example.com",
        password: "password123",
    })
    .await?;
    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "terminal-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");
    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    let container = GenericImage::new("lscr.io/linuxserver/openssh-server", "latest")
        .with_exposed_port(2222.tcp())
        .with_wait_for(WaitFor::message_on_stdout("[ls.io-init] done."))
        .with_env_var("PUID", "1000")
        .with_env_var("PGID", "1000")
        .with_env_var("TZ", "UTC")
        .with_env_var("USER_NAME", "deploy")
        .with_env_var("PUBLIC_KEY", key.public_key.trim())
        .start()
        .await
        .expect("openssh-server container should start");
    let host_port = container.get_host_port_ipv4(2222).await.unwrap();

    app.post("/servers")
        .acting_as(&user)
        .form([
            ("name", "dual-terminal"),
            ("host", "127.0.0.1"),
            ("port", &host_port.to_string()),
            ("username", "deploy"),
            ("ssh_key_id", &key.id.to_string()),
        ])
        .await
        .assert_redirect_to("/servers");
    let mut server = Server::query()
        .filter(Server::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    update!(server {
        agent_token: Some("s3cret")
    })
    .await?;

    let other_user = create!(User {
        name: "Other Terminal User",
        email: "terminal-other@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "Terminal Project",
        slug: "terminal-project",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web-app",
        container_id: Some(container.id()),
    })
    .await?;

    // Host connected: gRPC `Shell`.
    let panel_addr = tunnel_listener().await;
    let power_off = spawn_host(
        panel_addr,
        format!("{}.s3cret", server.id),
        "terminal-1",
        HostConfig {
            allow_shell: true,
            ..Default::default()
        },
    );
    let server = wait_until_live(server.id).await;

    let (ticket, port) = terminal::open_session(&server, user.id, 80, 24, Some("sh"))
        .await
        .unwrap();
    let mut socket = attach(&ticket, port).await;
    socket
        .send(Message::Binary(b"echo who-$(id -un)-end\n".to_vec().into()))
        .await
        .unwrap();
    read_until(&mut socket, &format!("who-{}-end", local_user())).await;

    socket
        .send(Message::Text(r#"{"type":"resize","cols":132,"rows":43}"#.into()))
        .await
        .unwrap();
    socket
        .send(Message::Binary(b"stty size\n".to_vec().into()))
        .await
        .unwrap();
    read_until(&mut socket, "43 132").await;

    socket.send(Message::Binary(b"exit 7\n".to_vec().into())).await.unwrap();
    read_until(&mut socket, "[process exited with code 7]").await;

    // Running service container terminal over HTTP + WebSocket (gRPC `docker exec -it`).
    app.post(format!("/services/{}/terminal", service.id))
        .acting_as(&other_user)
        .json(serde_json::json!({ "cols": 80, "rows": 24, "shell": "sh" }))
        .await
        .assert_forbidden();

    let response = app
        .post(format!("/services/{}/terminal", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "cols": 80, "rows": 24, "shell": "sh" }))
        .await;
    response.assert_ok();

    let body: serde_json::Value = response.json();
    let c_ticket = body["ticket"].as_str().expect("ticket");
    let c_port = body["ws_port"].as_u64().expect("ws_port") as u16;
    let mut c_socket = attach(c_ticket, c_port).await;
    let short_id = &container.id()[..12];
    c_socket
        .send(Message::Binary(b"echo inside-$(hostname)-end\n".to_vec().into()))
        .await
        .unwrap();
    read_until(&mut c_socket, &format!("inside-{short_id}-end")).await;
    c_socket
        .send(Message::Binary(b"exit 0\n".to_vec().into()))
        .await
        .unwrap();
    read_until(&mut c_socket, "[process exited with code 0]").await;

    // A ticket is single-use.
    let (mut reused, _) = connect_async(format!("ws://127.0.0.1:{port}/?ticket={ticket}"))
        .await
        .expect("handshake");
    assert!(!matches!(reused.next().await, Some(Ok(Message::Binary(_)))));

    // Host gone: SSH PTY.
    let _ = power_off.send(());
    let id = server.id;
    support::eventually("host disconnected", || async move {
        !app::services::agent::is_live(&Server::find(id).await.unwrap().unwrap())
    })
    .await;
    let server = Server::find(id).await?.unwrap();

    let (ticket, port) = terminal::open_session(&server, user.id, 100, 30, Some("sh"))
        .await
        .unwrap();
    let mut socket = attach(&ticket, port).await;
    socket
        .send(Message::Binary(b"echo who-$(id -un)-end\n".to_vec().into()))
        .await
        .unwrap();
    read_until(&mut socket, "who-deploy-end").await;
    Ok(())
}

#[laravel::test]
async fn an_offline_server_without_an_ssh_key_cannot_open_a_terminal(_app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Offline Owner",
        email: "terminal-offline@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "offline-terminal",
        host: "192.168.56.21",
    })
    .await?;

    let error = terminal::open_session(&server, user.id, 80, 24, None)
        .await
        .unwrap_err();
    assert!(error.contains("no SSH key attached for fallback"), "{error}");

    update!(server {
        transport: ServerTransport::Agent
    })
    .await?;
    let error = terminal::open_session(&server, user.id, 80, 24, None)
        .await
        .unwrap_err();
    assert_eq!(error, "Agent is not connected.");
    Ok(())
}
