//! `write_stdin` over the agent transport, whose host runs allow-listed programs and no shell.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use oxos::OsCli;
use oxos::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use oxos::file::FileMode;
use tokio::sync::mpsc;

/// Answers every command with success, except the one named by `failing`.
#[derive(Debug, Default)]
struct Host {
    failing: Option<&'static str>,
    seen: Mutex<Vec<AgentCommandRequest>>,
}

#[async_trait]
impl AgentTransport for Host {
    async fn execute(&self, request: AgentCommandRequest, _: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let code = i32::from(self.failing == Some(request.program.as_str()));
        self.seen.lock().unwrap().push(request);
        Ok(code)
    }
}

impl Host {
    fn executor(self: &Arc<Self>) -> CommandExecutor {
        CommandExecutor::Agent(AgentExecutor::new(self.clone()))
    }

    fn commands(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        seen.iter()
            .map(|r| format!("{} {}", r.program, r.args.join(" ")))
            .collect()
    }
}

#[tokio::test]
async fn a_mode_is_set_before_the_content_and_the_file_is_renamed_into_place() {
    let host = Arc::new(Host::default());
    let executor = host.executor();
    let cli = OsCli::new(&executor);
    let files = cli.file_api();

    files
        .file("/r/key")
        .write_stdin()
        .mode(FileMode::OwnerReadWrite)
        .execute("secret")
        .await
        .unwrap();

    let commands = host.commands();
    let staged = commands[0].strip_prefix("install -m 0600 /dev/null ").unwrap();
    assert!(staged.starts_with("/r/key.") && staged.ends_with(".tmp"), "{staged}");
    assert_eq!(commands[1], format!("dd of={staged} status=none"));
    assert_eq!(commands[2], format!("mv -f {staged} /r/key"));
    assert_eq!(commands.len(), 3);
    assert_eq!(host.seen.lock().unwrap()[1].stdin, b"secret");
}

#[tokio::test]
async fn a_failed_write_removes_the_staged_file_and_reports_the_failure() {
    let host = Arc::new(Host {
        failing: Some("dd"),
        ..Default::default()
    });
    let executor = host.executor();
    let cli = OsCli::new(&executor);
    let files = cli.file_api();

    let written = files.file("/r/a").write_stdin().atomic().execute("x").await;

    assert!(written.is_err());
    let commands = host.commands();
    assert!(commands.last().unwrap().starts_with("rm -f /r/a."), "{commands:?}");
    assert!(!commands.iter().any(|c| c.starts_with("mv ")));
}

#[tokio::test]
async fn a_private_write_creates_only_a_missing_file_and_a_plain_one_just_writes() {
    let host = Arc::new(Host {
        failing: Some("test"),
        ..Default::default()
    });
    let executor = host.executor();
    let cli = OsCli::new(&executor);
    let files = cli.file_api();

    files.file("/r/a").write_stdin().private().execute("x").await.unwrap();
    files.file("/r/b").write_stdin().execute("x").await.unwrap();

    assert_eq!(
        host.commands(),
        [
            "test -e /r/a",
            "install -m 0600 /dev/null /r/a",
            "dd of=/r/a status=none",
            "dd of=/r/b status=none",
        ]
    );
}
