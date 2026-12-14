mod common {
    pub mod fake_docker;
}

use common::fake_docker::FakeExec;
use oxos::docker::DockerCli;
use oxos::docker::handles::containers::{ContainerSocketExecStream, ExecEvent, ExecInput};
use oxos::exec::{CommandExecutor, LocalExecutor};
use std::os::unix::process::ExitStatusExt;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::timeout;

const LIMIT: Duration = Duration::from_secs(10);

async fn open(socket: &std::path::Path, container: &str) -> std::io::Result<ContainerSocketExecStream> {
    let cli = DockerCli::new_local();
    let containers = cli.containers();
    containers
        .socket_stream(container)
        .socket_path(socket.to_str().unwrap())
        .cmd(["sh"])
        .size(100, 30)
        .connect()
        .await
}

fn run(
    exec: ContainerSocketExecStream,
) -> (
    mpsc::Sender<ExecInput>,
    mpsc::Receiver<ExecEvent>,
    tokio::task::JoinHandle<()>,
) {
    let (input, requests) = mpsc::channel(8);
    let (events, output) = mpsc::channel(8);
    let bridge = tokio::spawn(exec.bridge(requests, events, CommandExecutor::Local(LocalExecutor::new())));
    (input, output, bridge)
}

async fn output_until(output: &mut mpsc::Receiver<ExecEvent>, expected: &str) {
    let mut seen = Vec::new();
    while !String::from_utf8_lossy(&seen).contains(expected) {
        match timeout(LIMIT, output.recv()).await.expect("output") {
            Some(ExecEvent::Output(data)) => seen.extend(data),
            other => panic!("stream ended with {other:?}"),
        }
    }
}

#[tokio::test]
async fn input_resize_and_exit_use_the_engine_api() {
    let directory = tempfile::tempdir().unwrap();
    let fake = FakeExec {
        exit_code: 3,
        ..Default::default()
    };
    let socket = fake.serve(directory.path());
    let (input, mut output, bridge) = run(open(&socket, "web").await.unwrap());

    input.send(ExecInput::Data(b"hello\n".to_vec())).await.unwrap();
    output_until(&mut output, "hello").await;
    input.send(ExecInput::Resize { cols: 80, rows: 24 }).await.unwrap();
    input.send(ExecInput::Data(b"exit\n".to_vec())).await.unwrap();
    assert_eq!(timeout(LIMIT, output.recv()).await.unwrap(), Some(ExecEvent::Exit(3)));
    timeout(LIMIT, bridge).await.unwrap().unwrap();

    assert!(fake.requested("POST /v1.45/containers/web/exec "));
    // Key order depends on whether `serde_json/preserve_order` is enabled by another crate.
    let start: serde_json::Value = serde_json::from_str(&fake.body("POST /v1.45/exec/e1/start ")).unwrap();
    assert_eq!(
        start,
        serde_json::json!({"ConsoleSize": [30, 100], "Detach": false, "Tty": true})
    );
    assert!(fake.requested("POST /v1.45/exec/e1/resize?h=24&w=80 "));
}

#[tokio::test]
async fn closing_the_terminal_hangs_up_the_exec_process() {
    let directory = tempfile::tempdir().unwrap();
    let mut child = tokio::process::Command::new("sleep").arg("60").spawn().unwrap();
    let pid = child.id().unwrap();
    // Stands in for the container id that the process's cgroup carries under Docker.
    let cgroup = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).unwrap();
    let fake = FakeExec {
        process: Some((pid, cgroup.trim().to_string())),
        ..Default::default()
    };
    let socket = fake.serve(directory.path());
    let (input, _output, bridge) = run(open(&socket, "web").await.unwrap());

    drop(input);
    let status = timeout(LIMIT, child.wait()).await.expect("process survived").unwrap();
    assert_eq!(status.signal(), Some(1));
    timeout(LIMIT, bridge).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_pid_outside_the_container_is_never_signalled() {
    let directory = tempfile::tempdir().unwrap();
    let mut child = tokio::process::Command::new("sleep")
        .arg("60")
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let fake = FakeExec {
        process: Some((child.id().unwrap(), "another-container".into())),
        ..Default::default()
    };
    let socket = fake.serve(directory.path());
    let (_input, output, bridge) = run(open(&socket, "web").await.unwrap());

    drop(output);
    timeout(LIMIT, bridge).await.unwrap().unwrap();
    assert!(child.try_wait().unwrap().is_none());
}

#[tokio::test]
async fn engine_errors_and_unsafe_names_are_reported() {
    let directory = tempfile::tempdir().unwrap();
    let fake = FakeExec::default();
    let socket = fake.serve(directory.path());

    let error = open(&socket, "missing").await.err().unwrap().to_string();
    assert!(error.contains("No such container"), "{error}");

    fake.requests.lock().unwrap().clear();
    assert!(open(&socket, "web/json?x=").await.is_err());
    assert!(fake.requests.lock().unwrap().is_empty());
}
