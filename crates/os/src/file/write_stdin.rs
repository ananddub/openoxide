use crate::escape_arg;
use crate::exec::script::IntoCommand;
use crate::exec::{CommandExecutor, ExecError, ExecResult};
use tokio_util::sync::CancellationToken;

use super::FileMode;

/// Writes the command's stdin to a file.
pub struct FileStdinWriteBuilder<'a> {
    executor: &'a CommandExecutor,
    path: String,
    mode: Option<FileMode>,
    private: bool,
    atomic: bool,
}

impl<'a> FileStdinWriteBuilder<'a> {
    pub(crate) fn new(executor: &'a CommandExecutor, path: String) -> Self {
        Self {
            executor,
            path,
            mode: None,
            private: false,
            atomic: false,
        }
    }

    /// Creates a missing file as owner-only (`umask 077`); an existing file keeps its mode.
    pub fn private(mut self) -> Self {
        self.private = true;
        self
    }

    /// Sets the mode after writing. A missing file is owner-only until then.
    pub fn mode(mut self, mode: FileMode) -> Self {
        self.mode = Some(mode);
        self
    }

    /// Writes a temporary sibling and renames it over the target, so readers never see a
    /// partial file. The result is owner-only unless `mode` says otherwise.
    pub fn atomic(mut self) -> Self {
        self.atomic = true;
        self
    }

    pub async fn execute(self, content: impl AsRef<[u8]>) -> ExecResult<()> {
        self.execute_cancelled(content, &CancellationToken::new()).await
    }

    pub async fn execute_cancelled(self, content: impl AsRef<[u8]>, cancel: &CancellationToken) -> ExecResult<()> {
        if matches!(self.executor, CommandExecutor::Agent(_)) {
            return self.execute_without_shell(content.as_ref(), cancel).await;
        }
        self.executor
            .run_with_stdin_cancelled("sh", ["-c", &self.build_str()], content.as_ref(), cancel)
            .await?;
        Ok(())
    }

    /// The agent host runs no shell, so the same write is made of single programs: the file is
    /// created empty with its final mode by `install`, then filled by `dd`, which keeps the mode
    /// and, unlike `tee`, does not echo the content back.
    async fn execute_without_shell(&self, content: &[u8], cancel: &CancellationToken) -> ExecResult<()> {
        if !self.atomic && self.mode.is_none() {
            if self.private && !self.exists().await? {
                self.create_empty(&self.path, FileMode::OwnerReadWrite).await?;
            }
            return self.fill(&self.path, content, cancel).await;
        }

        let staged = format!("{}.{}.tmp", self.path, uuid::Uuid::new_v4().simple());
        let mode = self.mode.unwrap_or(FileMode::OwnerReadWrite);
        let written = async {
            self.create_empty(&staged, mode).await?;
            self.fill(&staged, content, cancel).await?;
            self.executor.run("mv", ["-f", &staged, &self.path]).await.map(drop)
        }
        .await;
        if written.is_err() {
            // The write's own error is the one worth reporting.
            let _ = self.executor.run("rm", ["-f", &staged]).await;
        }
        written
    }

    async fn exists(&self) -> ExecResult<bool> {
        match self.executor.run("test", ["-e", &self.path]).await {
            Ok(_) => Ok(true),
            Err(ExecError::CommandFailed { .. }) => Ok(false),
            Err(error) => Err(error),
        }
    }

    async fn create_empty(&self, path: &str, mode: FileMode) -> ExecResult<()> {
        self.executor
            .run("install", ["-m", mode.as_str(), "/dev/null", path])
            .await
            .map(drop)
    }

    async fn fill(&self, path: &str, content: &[u8], cancel: &CancellationToken) -> ExecResult<()> {
        let target = format!("of={path}");
        self.executor
            .run_with_stdin_cancelled("dd", [target.as_str(), "status=none"], content, cancel)
            .await
            .map(drop)
    }
}

// Each form is one command or subshell, so a failed step fails the whole write even under `set -e`.
impl IntoCommand for FileStdinWriteBuilder<'_> {
    fn build_str(&self) -> String {
        let path = escape_arg(&self.path);
        if self.atomic {
            let mode = self.mode.unwrap_or(FileMode::OwnerReadWrite).as_str();
            return format!(
                "(tmp=$(mktemp {path}.XXXXXX) || exit 1; \
                 tee \"$tmp\" > /dev/null && chmod '{mode}' \"$tmp\" && mv -f \"$tmp\" {path} \
                 || {{ rm -f \"$tmp\"; exit 1; }})"
            );
        }

        let write = format!("tee {path} > /dev/null");
        match self.mode {
            Some(mode) => format!("(umask 077 && {write} && chmod '{}' {path})", mode.as_str()),
            None if self.private => format!("(umask 077 && {write})"),
            None => write,
        }
    }
}
