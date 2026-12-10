use super::{
    FileChmodBuilder, FileChownBuilder, FileContainsLineBuilder, FileCopyBuilder, FileDeleteBuilder, FileExistsBuilder,
    FileMoveBuilder, FileReadBuilder, FileReplaceBuilder, FileSha256Builder, FileStdinWriteBuilder, FileWriteBuilder,
};
use crate::exec::CommandExecutor;
use crate::exec::script::IntoCommand;

pub struct FileBuilder<'a> {
    pub(crate) executor: &'a CommandExecutor,
    pub(crate) path: String,
}

impl<'a> FileBuilder<'a> {
    pub fn new(executor: &'a CommandExecutor, path: impl IntoCommand) -> Self {
        Self {
            executor,
            path: path.build_str(),
        }
    }
    pub fn read(self) -> FileReadBuilder<'a> {
        FileReadBuilder::new(self.executor, self.path)
    }
    pub fn write(self, content: impl IntoCommand) -> FileWriteBuilder<'a> {
        FileWriteBuilder::new(self.executor, self.path, content, false)
    }
    pub fn append(self, content: impl IntoCommand) -> FileWriteBuilder<'a> {
        FileWriteBuilder::new(self.executor, self.path, content, true)
    }
    pub fn write_stdin(self) -> FileStdinWriteBuilder<'a> {
        FileStdinWriteBuilder::new(self.executor, self.path)
    }
    pub fn verify_sha256(self, digest: impl Into<String>) -> FileSha256Builder<'a> {
        FileSha256Builder::new(self.executor, self.path, digest)
    }
    pub fn contains_line(self, line: impl Into<String>) -> FileContainsLineBuilder<'a> {
        FileContainsLineBuilder::new(self.executor, self.path, line)
    }
    pub fn exists(self) -> FileExistsBuilder<'a> {
        FileExistsBuilder::new(self.executor, self.path)
    }
    pub fn copy(self, target: impl IntoCommand) -> FileCopyBuilder<'a> {
        FileCopyBuilder::new(self.executor, self.path, target)
    }
    pub fn move_to(self, target: impl IntoCommand) -> FileMoveBuilder<'a> {
        FileMoveBuilder::new(self.executor, self.path, target)
    }
    pub fn rename(self, target: impl IntoCommand) -> FileMoveBuilder<'a> {
        FileMoveBuilder::new(self.executor, self.path, target)
    }
    pub fn delete(self) -> FileDeleteBuilder<'a> {
        FileDeleteBuilder::new(self.executor, self.path)
    }
    pub fn chmod(self, mode: super::FileMode) -> FileChmodBuilder<'a> {
        FileChmodBuilder::new(self.executor, self.path, mode)
    }
    pub fn chown(self, owner: impl IntoCommand) -> FileChownBuilder<'a> {
        FileChownBuilder::new(self.executor, self.path, owner)
    }
    pub fn replace(self, old: impl IntoCommand, new: impl IntoCommand) -> FileReplaceBuilder<'a> {
        FileReplaceBuilder::new(self.executor, self.path, old, new)
    }
}
