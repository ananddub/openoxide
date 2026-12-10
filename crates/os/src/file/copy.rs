use crate::exec::script::{IntoCommand, sh, shell_single_quote};
use crate::exec::{CommandExecutor, ExecOutput, ExecResult};

pub struct FileCopyBuilder<'a> {
    executor: &'a CommandExecutor,
    source: String,
    target: String,
    force: bool,
    preserve: bool,
}

impl<'a> FileCopyBuilder<'a> {
    pub fn new(executor: &'a CommandExecutor, source: impl IntoCommand, target: impl IntoCommand) -> Self {
        Self {
            executor,
            source: source.build_str(),
            target: target.build_str(),
            force: true,
            preserve: false,
        }
    }

    pub fn force(mut self, force: bool) -> Self {
        self.force = force;
        self
    }

    /// Keeps mode, ownership and timestamps (`cp -p`).
    pub fn preserve(mut self, preserve: bool) -> Self {
        self.preserve = preserve;
        self
    }

    pub async fn execute(self) -> ExecResult<ExecOutput> {
        if self.force {
            self.script().execute(self.executor).await
        } else {
            let mut args = Vec::new();
            if self.preserve {
                args.push("-p".to_owned());
            }
            args.extend([self.source, self.target]);
            self.executor.run("cp", args).await
        }
    }

    fn script(&self) -> Vec<crate::exec::script::ShellIR> {
        let source = self.source.as_str();
        let target = self.target.as_str();
        let flags = if self.preserve { "-fp" } else { "-f" };
        sh!(if cmd("test", "-f", dynamic!(source)) {
            cmd("cp", dynamic!(flags), dynamic!(source), dynamic!(target));
        } else {
            cmd("true");
        })
    }
}

impl IntoCommand for FileCopyBuilder<'_> {
    fn build_str(&self) -> String {
        if self.force {
            return self.script().build_str();
        }
        let flags = if self.preserve { "-p " } else { "" };
        format!(
            "cp {flags}{} {}",
            shell_single_quote(&self.source),
            shell_single_quote(&self.target)
        )
    }
}
