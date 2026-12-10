use crate::escape_arg;
use crate::exec::script::{IntoCommand, shell_single_quote};
use crate::exec::{CommandExecutor, ExecOutput, ExecResult};

/// `sha256sum -c` against an expected hex digest.
pub struct FileSha256Builder<'a> {
    executor: &'a CommandExecutor,
    path: String,
    digest: String,
}

impl<'a> FileSha256Builder<'a> {
    pub(crate) fn new(executor: &'a CommandExecutor, path: String, digest: impl Into<String>) -> Self {
        Self {
            executor,
            path,
            digest: digest.into(),
        }
    }

    fn checksum_line(&self) -> String {
        format!("{}  {}", self.digest, self.path)
    }

    pub async fn run(self) -> ExecResult<ExecOutput> {
        let line = format!("{}\n", self.checksum_line());
        self.executor.run_with_stdin("sha256sum", ["-c", "-"], line).await
    }
}

impl IntoCommand for FileSha256Builder<'_> {
    fn build_str(&self) -> String {
        format!(
            "printf '%s\\n' {} | sha256sum '-c' '-'",
            shell_single_quote(&self.checksum_line())
        )
    }
}

/// `grep -qxF`: succeeds when the file holds exactly this line.
pub struct FileContainsLineBuilder<'a> {
    executor: &'a CommandExecutor,
    path: String,
    line: String,
}

impl<'a> FileContainsLineBuilder<'a> {
    pub(crate) fn new(executor: &'a CommandExecutor, path: String, line: impl Into<String>) -> Self {
        Self {
            executor,
            path,
            line: line.into(),
        }
    }

    pub async fn run(self) -> ExecResult<ExecOutput> {
        self.executor.run("grep", ["-qxF", "--", &self.line, &self.path]).await
    }
}

impl IntoCommand for FileContainsLineBuilder<'_> {
    fn build_str(&self) -> String {
        format!(
            "grep -qxF -- {} {}",
            shell_single_quote(&self.line),
            escape_arg(&self.path)
        )
    }
}
