mod common;
#[path = "../../os/tests/common/fake_docker.rs"]
mod fake_docker;

use agent_grpc::v1::*;
use common::*;
use fake_docker::FakeExec;
use std::time::Duration;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

const LIMIT: Duration = Duration::from_secs(10);

fn message(payload: shell_message::Payload) -> ShellMessage {
    ShellMessage { payload: Some(payload) }
}

#[tokio::test]
async fn container_shell_streams_over_the_docker_socket() {
    let directory = tempfile::tempdir().unwrap();
    let fake = FakeExec {
        exit_code: 7,
        ..Default::default()
    };
    let socket = fake.serve(directory.path());
    let mut h = start_host_with(true, |config| config.policy.unix_sockets = vec![socket]).await;

    let (tx, rx) = tokio::sync::mpsc::channel(8);
    tx.send(message(shell_message::Payload::Open(ShellOpen {
        container: "web".into(),
        cols: 100,
        rows: 30,
        ..Default::default()
    })))
    .await
    .unwrap();
    let mut out = h.client.shell(ReceiverStream::new(rx)).await.unwrap().into_inner();
    for input in ["ping\n", "exit\n"] {
        tx.send(message(shell_message::Payload::Input(ShellInput {
            data: input.into(),
        })))
        .await
        .unwrap();
        if input == "exit\n" {
            break;
        }
        let mut seen = String::new();
        while !seen.contains("ping") {
            let next = tokio::time::timeout(LIMIT, out.next()).await.expect("output");
            if let Some(shell_message::Payload::Stdout(o)) = next.unwrap().unwrap().payload {
                seen.push_str(&String::from_utf8_lossy(&o.data));
            }
        }
    }
    let mut code = None;
    while let Some(next) = tokio::time::timeout(LIMIT, out.next()).await.expect("exit") {
        if let Some(shell_message::Payload::Exit(exit)) = next.unwrap().payload {
            code = Some(exit.exit_code);
        }
    }
    assert_eq!(code, Some(7));
    assert!(fake.requested("POST /v1.45/containers/web/exec "));
}
