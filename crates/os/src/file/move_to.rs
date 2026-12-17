use crate::exec::script::{IntoCommand, shell_single_quote};
use crate::exec::{CommandExecutor, ExecOutput, ExecResult};

pub struct FileMoveBuilder<'a> {
    executor: &'a CommandExecutor,
    source: String,
    target: String,
    force: bool,
}

impl<'a> FileMoveBuilder<'a> {
    pub fn new(executor: &'a CommandExecutor, source: impl IntoCommand, target: impl IntoCommand) -> Self {
        Self {
            executor,
            source: source.build_str(),
            target: target.build_str(),
            force: false,
        }
    }

    /// Overwrite the target without prompting (`mv -f`).
    pub fn force(mut self) -> Self {
        self.force = true;
        self
    }

    pub async fn execute(self) -> ExecResult<ExecOutput> {
        let args: Vec<String> = if self.force {
            vec!["-f".into(), self.source, self.target]
        } else {
            vec![self.source, self.target]
        };
        self.executor.run("mv", args).await
    }
}

impl IntoCommand for FileMoveBuilder<'_> {
    fn build_str(&self) -> String {
        let safe_src = shell_single_quote(&self.source);
        let safe_dst = shell_single_quote(&self.target);
        let flag = if self.force { " -f" } else { "" };
        format!("mv{} {} {}", flag, safe_src, safe_dst)
    }
}
