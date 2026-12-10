use crate::escape_arg;
use crate::exec::script::IntoCommand;
use crate::exec::{CommandExecutor, ExecResult};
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
        self.executor
            .run_with_stdin("sh", ["-c", &self.build_str()], content)
            .await?;
        Ok(())
    }

    pub async fn execute_cancelled(self, content: impl AsRef<[u8]>, cancel: &CancellationToken) -> ExecResult<()> {
        self.executor
            .run_with_stdin_cancelled("sh", ["-c", &self.build_str()], content.as_ref(), cancel)
            .await?;
        Ok(())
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
