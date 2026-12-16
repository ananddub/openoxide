use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use builder::{Command, LineSplitter, Plan};
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Emits scripted chunks with a pause between them, then exits with `exit`.
#[derive(Debug)]
struct Script {
    chunks: Vec<ExecStreamEvent>,
    exit: i32,
    seen: Mutex<Vec<Vec<String>>>,
}

#[async_trait]
impl AgentTransport for Script {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        self.seen.lock().unwrap().push(request.args);
        for chunk in &self.chunks {
            let _ = output.send(chunk.clone()).await;
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        Ok(self.exit)
    }
}

fn executor(chunks: Vec<ExecStreamEvent>, exit: i32) -> (Arc<Script>, CommandExecutor) {
    let script = Arc::new(Script {
        chunks,
        exit,
        seen: Mutex::default(),
    });
    (script.clone(), CommandExecutor::Agent(AgentExecutor::new(script)))
}

fn plan() -> Plan {
    Plan {
        tool: None,
        files: Vec::new(),
        commands: vec![Command {
            program: "docker",
            args: vec!["image".into(), "build".into()],
            env: Vec::new(),
        }],
    }
}

fn out(text: &str) -> ExecStreamEvent {
    ExecStreamEvent::Stdout(text.as_bytes().to_vec())
}

#[tokio::test]
async fn lines_arrive_while_the_command_is_still_running() {
    let (_, executor) = executor(vec![out("step 1\n"), out("step 2\n")], 0);
    let started = std::time::Instant::now();
    let mut seen = Vec::new();
    plan()
        .run_streamed(&executor, &CancellationToken::new(), |line| {
            seen.push((line.to_owned(), started.elapsed()));
        })
        .await
        .unwrap();
    assert_eq!(seen[0].0, "step 1");
    assert_eq!(seen[1].0, "step 2");
    // The first line is delivered before the transport finished pausing after the second chunk.
    assert!(seen[0].1 < Duration::from_millis(70), "{:?}", seen[0].1);
}

#[tokio::test]
async fn a_failing_command_reports_the_last_lines() {
    let (_, executor) = executor(vec![out("compiling\n"), ExecStreamEvent::Stderr(b"boom\n".to_vec())], 2);
    let mut seen = Vec::new();
    let error = plan()
        .run_streamed(&executor, &CancellationToken::new(), |line| seen.push(line.to_owned()))
        .await
        .unwrap_err();
    assert_eq!(seen, ["compiling", "boom"]);
    assert!(error.to_string().contains("boom"), "{error}");
}

#[tokio::test]
async fn run_with_still_hands_over_collected_output() {
    let (_, executor) = executor(vec![out("a\n"), out("b\n")], 0);
    let mut outputs = Vec::new();
    plan()
        .run_with(&executor, &CancellationToken::new(), |o| outputs.push(o.stdout))
        .await
        .unwrap();
    assert_eq!(outputs, ["a\nb\n"]);
}

#[tokio::test]
async fn run_with_fails_on_a_non_zero_exit() {
    let (_, executor) = executor(vec![ExecStreamEvent::Stderr(b"nope\n".to_vec())], 1);
    let error = plan()
        .run_with(&executor, &CancellationToken::new(), |_| {})
        .await
        .unwrap_err();
    assert!(error.to_string().contains("nope"), "{error}");
}

#[test]
fn splitter_joins_lines_across_chunks() {
    let mut splitter = LineSplitter::new();
    assert!(splitter.push(b"hel").is_empty());
    assert_eq!(splitter.push(b"lo\nwor"), ["hello"]);
    assert_eq!(splitter.finish().as_deref(), Some("wor"));
    assert_eq!(splitter.finish(), None);
}

#[test]
fn splitter_keeps_the_last_progress_frame_and_strips_ansi() {
    let mut splitter = LineSplitter::new();
    let lines = splitter.push(b"Receiving: 10%\rReceiving: 55%\r\x1b[2K\x1b[32mReceiving: 100%\x1b[0m\r\ndone\r\n\n");
    assert_eq!(lines, ["Receiving: 100%", "done"]);
}

#[test]
fn splitter_strips_ansi_sequences_split_over_chunks() {
    let mut splitter = LineSplitter::new();
    assert!(splitter.push(b"\x1b[3").is_empty());
    assert_eq!(splitter.push(b"1mred\x1b[0m\n"), ["red"]);
}
