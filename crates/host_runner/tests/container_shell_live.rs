//! `Shell` into a real container: `cargo test -p host_runner --test container_shell_live -- --ignored`.

mod common;

use agent_grpc::v1::*;
use common::*;
use std::time::Duration;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

const LIMIT: Duration = Duration::from_secs(10);
const CONTAINER: &str = "openoxide-shell-live";

fn docker(args: &[&str]) -> String {
    let out = std::process::Command::new("docker").args(args).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

struct Container;

impl Drop for Container {
    fn drop(&mut self) {
        docker(&["rm", "-f", CONTAINER]);
    }
}

async fn open(
    host: &mut TestHost,
    shell: &str,
) -> (tokio::sync::mpsc::Sender<ShellMessage>, tonic::Streaming<ShellMessage>) {
    let (tx, rx) = tokio::sync::mpsc::channel(8);
    tx.send(ShellMessage {
        payload: Some(shell_message::Payload::Open(ShellOpen {
            container: CONTAINER.into(),
            shell: shell.into(),
            cols: 100,
            rows: 30,
            ..Default::default()
        })),
    })
    .await
    .unwrap();
    let out = host.client.shell(ReceiverStream::new(rx)).await.unwrap().into_inner();
    (tx, out)
}

async fn type_line(tx: &tokio::sync::mpsc::Sender<ShellMessage>, line: &str) {
    let data = format!("{line}\n").into_bytes();
    tx.send(ShellMessage {
        payload: Some(shell_message::Payload::Input(ShellInput { data })),
    })
    .await
    .unwrap();
}

/// Output up to `needle`, or the exit code if the shell ends first.
async fn read_until(out: &mut tonic::Streaming<ShellMessage>, needle: &str) -> (String, Option<i32>) {
    let mut seen = String::new();
    while !seen.contains(needle) {
        let next = tokio::time::timeout(LIMIT, out.next())
            .await
            .unwrap_or_else(|_| panic!("waiting for `{needle}`; saw {seen:?}"));
        match next.and_then(Result::ok).and_then(|m| m.payload) {
            Some(shell_message::Payload::Stdout(o)) => seen.push_str(&String::from_utf8_lossy(&o.data)),
            Some(shell_message::Payload::Exit(e)) => return (seen, Some(e.exit_code)),
            _ => return (seen, None),
        }
    }
    (seen, None)
}

async fn gone(command: &str) {
    for _ in 0..100 {
        if !docker(&["top", CONTAINER]).contains(command) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("`{command}` outlived its terminal: {}", docker(&["top", CONTAINER]));
}

#[tokio::test]
#[ignore = "needs a Docker daemon and the redis:8 image"]
async fn container_shell_against_the_real_daemon() {
    // The exec runs as this user, so the test can signal it without being root like the agent.
    let uid = unsafe { libc::getuid() }.to_string();
    docker(&[
        "run", "-d", "--user", &uid, "--name", CONTAINER, "redis:8", "sleep", "300",
    ]);
    let _container = Container;
    let mut h = start_host(true).await;

    let (tx, mut out) = open(&mut h, "bash").await;
    type_line(&tx, "stty size; echo $((6*7))-done").await;
    let (seen, _) = read_until(&mut out, "42-done").await;
    assert!(seen.contains("30 100"), "{seen:?}");
    tx.send(ShellMessage {
        payload: Some(shell_message::Payload::Resize(ShellResize { cols: 80, rows: 24 })),
    })
    .await
    .unwrap();
    type_line(&tx, "stty size").await;
    read_until(&mut out, "24 80").await;
    type_line(&tx, "exit 3").await;
    assert_eq!(read_until(&mut out, "never").await.1, Some(3));

    // A shell the image lacks ends the terminal with Docker's message.
    let (_tx, mut out) = open(&mut h, "zsh").await;
    let (seen, code) = read_until(&mut out, "never").await;
    assert!(seen.contains("zsh"), "{seen:?}");
    assert!(code.is_some_and(|code| code != 0), "{code:?}");

    // Disconnect with a foreground job running.
    let (tx, mut out) = open(&mut h, "bash").await;
    type_line(&tx, "echo started-$((6*7)); sleep 200").await;
    read_until(&mut out, "started-42").await;
    drop((tx, out));
    gone("sleep 200").await;
    gone("bash").await;
}
