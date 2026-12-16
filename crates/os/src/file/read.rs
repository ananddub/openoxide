use crate::exec::script::{IntoCommand, shell_single_quote};
use crate::exec::{CommandExecutor, ExecOutput, ExecResult};

pub struct FileReadBuilder<'a> {
    executor: &'a CommandExecutor,
    path: String,
    number: bool,
    squeeze_blank: bool,
    from_byte: u64,
    max_bytes: Option<u64>,
}

impl<'a> FileReadBuilder<'a> {
    pub fn new(executor: &'a CommandExecutor, path: String) -> Self {
        Self {
            executor,
            path,
            number: false,
            squeeze_blank: false,
            from_byte: 0,
            max_bytes: None,
        }
    }

    pub fn number(mut self, val: bool) -> Self {
        self.number = val;
        self
    }

    pub fn squeeze_blank(mut self, val: bool) -> Self {
        self.squeeze_blank = val;
        self
    }

    /// Skips the first `offset` bytes. A range read ignores `number` and `squeeze_blank`.
    pub fn from_byte(mut self, offset: u64) -> Self {
        self.from_byte = offset;
        self
    }

    pub fn max_bytes(mut self, limit: u64) -> Self {
        self.max_bytes = Some(limit);
        self
    }

    /// The program and arguments, for running the read somewhere else (such as a container
    /// entrypoint). A range read is a single `dd`, so no shell or pipe is involved; both GNU and
    /// BusyBox support these flags.
    pub fn command(&self) -> (&'static str, Vec<String>) {
        if self.from_byte > 0 || self.max_bytes.is_some() {
            let mut args = vec![
                format!("if={}", self.path),
                "bs=65536".to_owned(),
                "status=none".to_owned(),
                "iflag=skip_bytes,count_bytes".to_owned(),
                format!("skip={}", self.from_byte),
            ];
            if let Some(limit) = self.max_bytes {
                args.push(format!("count={limit}"));
            }
            return ("dd", args);
        }
        let mut args = Vec::new();
        if self.number {
            args.push("-n".to_owned());
        }
        if self.squeeze_blank {
            args.push("-s".to_owned());
        }
        args.push(self.path.clone());
        ("cat", args)
    }

    pub async fn execute(self) -> ExecResult<ExecOutput> {
        let (program, args) = self.command();
        self.executor.run(program, args).await
    }
}

impl<'a> IntoCommand for FileReadBuilder<'a> {
    fn build_str(&self) -> String {
        let (program, args) = self.command();
        std::iter::once(program.to_owned())
            .chain(args.iter().map(|arg| {
                if arg.starts_with('-') && arg.len() == 2 {
                    arg.clone()
                } else {
                    shell_single_quote(arg)
                }
            }))
            .collect::<Vec<_>>()
            .join(" ")
    }
}
