//! The container terminal on an SSH-only server: Engine API exec over a forwarded Docker socket.
//! The "server" is an sshd container with no `docker` CLI; the live test lets it share this
//! machine's pid namespace and Docker daemon.

use std::time::Duration;

use app::models::{Server, ServerTransport, SshKey, User};
use app::services::terminal;
use futures_util::{SinkExt, StreamExt};
use laravel::model::create;
use laravel::testing::prelude::*;
use testcontainers::core::{IntoContainerPort, Mount, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{GenericImage, ImageExt};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

const SSHD: &str = "ssh-keygen -A >/dev/null \
    && mkdir -p /root/.ssh && echo \"$PUBLIC_KEY\" > /root/.ssh/authorized_keys \
    && sed -i 's/^root:!/root:*/' /etc/shadow \
    && echo ready \
    && exec /usr/sbin/sshd.pam -D -e -f /dev/null -p 2222 -o PermitRootLogin=yes -o UsePAM=yes";

async fn generate_key(app: &Application, user: &User) -> laravel::Result<SshKey> {
    app.post("/ssh-keys")
        .acting_as(user)
        .form([("name", "terminal-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");
    Ok(SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first()
        .await?
        .unwrap())
}

async fn ssh_only_server(user: &User, key: &SshKey, port: u16, username: &str) -> laravel::Result<Server> {
    create!(Server {
        user_id: user.id,
        name: "ssh-only",
        host: "127.0.0.1",
        port: i32::from(port),
        username: username,
        ssh_key_id: Some(key.id),
        transport: ServerTransport::Ssh,
    })
    .await
}

async fn attach(ticket: &str, port: u16) -> Socket {
    let (socket, _) = connect_async(format!("ws://127.0.0.1:{port}/?ticket={ticket}"))
        .await
        .expect("terminal websocket");
    socket
}

async fn read_until(socket: &mut Socket, needle: &str) {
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
}

async fn type_line(socket: &mut Socket, line: &str) {
    socket
        .send(Message::Binary(format!("{line}\n").into_bytes().into()))
        .await
        .unwrap();
}

fn processes(container: &str) -> String {
    let top = std::process::Command::new("docker")
        .args(["top", container])
        .output()
        .unwrap();
    String::from_utf8_lossy(&top.stdout).into_owned()
}

#[laravel::test]
async fn a_server_without_docker_socket_access_reports_why(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Socketless Owner",
        email: "socketless@example.com",
        password: "password123",
    })
    .await?;
    let key = generate_key(&app, &user).await?;
    let sshd = GenericImage::new("lscr.io/linuxserver/openssh-server", "latest")
        .with_exposed_port(2222.tcp())
        .with_wait_for(WaitFor::message_on_stdout("[ls.io-init] done."))
        .with_env_var("USER_NAME", "deploy")
        .with_env_var("PUBLIC_KEY", key.public_key.trim())
        .start()
        .await
        .expect("openssh-server container should start");
    let server = ssh_only_server(&user, &key, sshd.get_host_port_ipv4(2222).await.unwrap(), "deploy").await?;

    let error = terminal::open_container_session(&server, "web", user.id, 80, 24, Some("sh"))
        .await
        .unwrap_err();
    assert!(
        error.starts_with("Cannot open a container terminal through /var/run/docker.sock over SSH:"),
        "{error}"
    );
    Ok(())
}

#[laravel::test]
#[ignore = "needs Docker and lets a throwaway container drive it"]
async fn an_ssh_only_server_opens_container_terminals_through_the_engine_api(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Container Terminal Owner",
        email: "container-terminal@example.com",
        password: "password123",
    })
    .await?;
    let key = generate_key(&app, &user).await?;

    let sshd = GenericImage::new("lscr.io/linuxserver/openssh-server", "latest")
        .with_entrypoint("/bin/sh")
        .with_exposed_port(2222.tcp())
        .with_wait_for(WaitFor::message_on_stdout("ready"))
        .with_cmd(["-c", SSHD])
        .with_env_var("PUBLIC_KEY", key.public_key.trim())
        .with_mount(Mount::bind_mount("/var/run/docker.sock", "/var/run/docker.sock"))
        .with_security_opt("label=disable")
        .with_cgroupns_mode(testcontainers::core::CgroupnsMode::Host)
        .with_host_config_modifier(|host| host.pid_mode = Some("host".into()))
        .start()
        .await
        .expect("sshd container should start");
    let target = GenericImage::new("redis", "8")
        .with_wait_for(WaitFor::message_on_stdout("Ready to accept connections"))
        .start()
        .await
        .expect("target container should start");

    let server = ssh_only_server(&user, &key, sshd.get_host_port_ipv4(2222).await.unwrap(), "root").await?;

    let (ticket, port) = terminal::open_container_session(&server, target.id(), user.id, 100, 30, Some("sh"))
        .await
        .unwrap();
    let mut socket = attach(&ticket, port).await;
    type_line(&mut socket, "stty size; echo inside-$(hostname)-end").await;
    read_until(&mut socket, "30 100").await;
    read_until(&mut socket, &format!("inside-{}-end", &target.id()[..12])).await;
    socket
        .send(Message::Text(r#"{"type":"resize","cols":132,"rows":43}"#.into()))
        .await
        .unwrap();
    type_line(&mut socket, "stty size").await;
    read_until(&mut socket, "43 132").await;
    // Only the Engine API reports an exit code over SSH.
    type_line(&mut socket, "exit 3").await;
    read_until(&mut socket, "[process exited with code 3]").await;

    for shell in ["sh", "bash"] {
        let (ticket, port) = terminal::open_container_session(&server, target.id(), user.id, 80, 24, Some(shell))
            .await
            .unwrap();
        let mut socket = attach(&ticket, port).await;
        type_line(&mut socket, "echo started-$((6*7)); sleep 600").await;
        read_until(&mut socket, "started-42").await;
        eventually("sleep runs", || processes(target.id()).contains("sleep 600")).await;
        socket.close(None).await.unwrap();
        eventually("disconnect stops the exec", || {
            let top = processes(target.id());
            !top.contains("sleep 600") && !top.contains(&format!(" {shell}\n"))
        })
        .await;
    }
    Ok(())
}

async fn eventually(what: &str, check: impl Fn() -> bool) {
    for _ in 0..100 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("timed out: {what}");
}
