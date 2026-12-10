use crate::exec::script::IntoCommand;
use crate::exec::{CommandExecutor, ExecOutput, ExecResult};

pub struct CommandExistsBuilder<'a> {
    executor: &'a CommandExecutor,
    binary: String,
}

impl<'a> CommandExistsBuilder<'a> {
    pub(crate) fn new(executor: &'a CommandExecutor, binary: impl IntoCommand) -> Self {
        Self {
            executor,
            binary: binary.build_str(),
        }
    }

    pub async fn run(self) -> ExecResult<ExecOutput> {
        self.script().execute(self.executor).await
    }

    fn script(&self) -> Vec<crate::exec::script::ShellIR> {
        let binary = self.binary.as_str();
        vec![crate::exec::script::ShellIR::Raw(format!(
            "PATH=\"$PATH:/sbin:/usr/sbin:/usr/local/bin:/usr/local/sbin:/nix/var/nix/profiles/default/bin:~/.nix-profile/bin\" command -v {binary} >/dev/null 2>&1"
        ))]
    }
}

impl IntoCommand for CommandExistsBuilder<'_> {
    fn build_str(&self) -> String {
        self.script().build_str()
    }
}

#[cfg(test)]
#[path = "exists_test.rs"]
mod tests;
