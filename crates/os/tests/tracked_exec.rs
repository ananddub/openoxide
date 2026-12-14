use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use oxos::docker::DockerCli;
use oxos::docker::handles::containers::ShellKind;
use oxos::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use tokio::sync::mpsc;

#[derive(Debug, Default)]
struct Recorder(Mutex<Vec<Vec<String>>>);

#[async_trait]
impl AgentTransport for Recorder {
    async fn execute(&self, request: AgentCommandRequest, _: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        self.0.lock().unwrap().push(request.args);
        Ok(0)
    }
}

async fn tracked(shell: Option<ShellKind>) -> Vec<String> {
    let recorder = Arc::new(Recorder::default());
    let cli = DockerCli::from_executor(CommandExecutor::Agent(AgentExecutor::new(recorder.clone())));
    let containers = cli.containers();
    let mut exec = containers.exec("web");
    if let Some(shell) = shell {
        exec = exec.shell_kind(shell);
    }
    exec.run_tracked("marker", "echo \"$HOME\"; true").await.unwrap();
    recorder.0.lock().unwrap().remove(0)
}

#[tokio::test]
async fn the_command_is_a_positional_argument_of_the_chosen_shell() {
    for (shell, script) in [
        (None, "sh -c \"$1\"; exit $?"),
        (Some(ShellKind::Sh), "sh -c \"$1\"; exit $?"),
        (Some(ShellKind::Bash), "bash -c \"$1\"; exit $?"),
    ] {
        assert_eq!(
            tracked(shell).await,
            [
                "container",
                "exec",
                "web",
                "sh",
                "-c",
                script,
                "marker",
                "echo \"$HOME\"; true"
            ]
        );
    }
}
