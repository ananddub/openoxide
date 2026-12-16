use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use oxos::OsCli;
use oxos::docker::DockerCli;
use oxos::exec::script::IntoCommand;
use oxos::exec::{
    AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecError, ExecResult, ExecStreamEvent,
    LocalExecutor,
};
use oxos::git::GitCli;
use oxos::ssh::russh_client::append_tail;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Records each request and emits two stdout chunks with a pause between them.
#[derive(Debug, Default)]
struct Recorder(Mutex<Vec<AgentCommandRequest>>);

#[async_trait]
impl AgentTransport for Recorder {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        self.0.lock().unwrap().push(request);
        let _ = output.send(ExecStreamEvent::Stdout(b"one\n".to_vec())).await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        let _ = output.send(ExecStreamEvent::Stdout(b"two\n".to_vec())).await;
        Ok(0)
    }
}

fn agent() -> (Arc<Recorder>, CommandExecutor) {
    let recorder = Arc::new(Recorder::default());
    (recorder.clone(), CommandExecutor::Agent(AgentExecutor::new(recorder)))
}

#[tokio::test]
async fn stream_cancelled_delivers_chunks_before_the_command_ends() {
    let (_, executor) = agent();
    let (tx, mut rx) = mpsc::channel(8);
    let cancel = CancellationToken::new();
    let task = tokio::spawn(async move { executor.run_stream_cancelled("true", ["x"], tx, &cancel).await });
    assert_eq!(rx.recv().await, Some(ExecStreamEvent::Stdout(b"one\n".to_vec())));
    assert!(!task.is_finished());
    assert_eq!(rx.recv().await, Some(ExecStreamEvent::Stdout(b"two\n".to_vec())));
    assert!(task.await.unwrap().unwrap().success());
}

#[tokio::test]
async fn stream_cancelled_stops_a_running_local_command() {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let (tx, _rx) = mpsc::channel(8);
    let cancel = CancellationToken::new();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(100)).await;
        trigger.cancel();
    });
    let started = std::time::Instant::now();
    let result = executor.run_stream_cancelled("sleep", ["30"], tx, &cancel).await;
    assert!(matches!(result, Err(ExecError::StreamCancelled)));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[tokio::test]
async fn git_clone_and_fetch_can_ask_for_progress() {
    let (recorder, executor) = agent();
    let git = GitCli::from_executor(executor);
    assert!(
        git.clone("https://example.com/r.git")
            .progress()
            .print()
            .contains("--progress")
    );
    let (tx, mut rx) = mpsc::channel(8);
    git.fetch()
        .progress()
        .stream_cancelled(tx, &CancellationToken::new())
        .await
        .unwrap();
    while rx.recv().await.is_some() {}
    assert!(recorder.0.lock().unwrap()[0].args.iter().any(|a| a == "--progress"));
}

#[tokio::test]
async fn docker_pull_and_compose_up_stream_through_the_executor() {
    let (recorder, executor) = agent();
    let cli = DockerCli::from_executor(executor);
    let (tx, mut rx) = mpsc::channel(8);
    cli.images().pull("alpine").stream(tx).await.unwrap();
    assert_eq!(rx.recv().await, Some(ExecStreamEvent::Stdout(b"one\n".to_vec())));
    let (tx, _rx) = mpsc::channel(8);
    cli.compose().up().detach().stream(tx).await.unwrap();
    let seen = recorder.0.lock().unwrap();
    assert!(
        seen[0]
            .args
            .ends_with(&["image".into(), "pull".into(), "alpine".into()])
    );
    assert!(seen[1].args.iter().any(|a| a == "up"));
}

#[tokio::test]
async fn compose_pull_is_not_quiet() {
    let (recorder, executor) = agent();
    let cli = DockerCli::from_executor(executor);
    cli.compose().pull().run().await.unwrap();
    assert!(!recorder.0.lock().unwrap()[0].args.iter().any(|a| a == "--quiet"));
}

#[test]
fn installers_show_download_progress_and_keep_errors_visible() {
    let (_, executor) = agent();
    let os = OsCli::new(&executor);
    let shell = os.shell_installer("https://example.com/i.sh").build_str();
    let tar = os.tarball_installer("https://example.com/a.tgz", "/opt/a").build_str();
    for script in [shell, tar] {
        assert!(script.contains("==> Downloading"));
        assert!(script.contains("curl -fL --progress-bar"));
        assert!(!script.contains("-fsSL"));
    }
}

#[test]
fn append_tail_keeps_the_newest_bytes() {
    let mut buf = Vec::new();
    append_tail(&mut buf, b"abcd", 6);
    append_tail(&mut buf, b"efgh", 6);
    assert_eq!(buf, b"cdefgh");
    append_tail(&mut buf, b"0123456789", 6);
    assert_eq!(buf, b"456789");
}

#[test]
fn append_tail_preserves_probe_lines_after_a_large_output() {
    let mut buf = Vec::new();
    for _ in 0..100 {
        append_tail(&mut buf, &vec![b'x'; 10_000], 256 * 1024);
    }
    append_tail(&mut buf, b"\ndistribution=ubuntu\n", 256 * 1024);
    assert!(buf.len() <= 256 * 1024);
    assert!(buf.ends_with(b"distribution=ubuntu\n"));
}
