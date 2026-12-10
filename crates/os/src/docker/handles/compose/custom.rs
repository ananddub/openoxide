use crate::docker::{DockerCli, DockerOutput, DockerResult, core::ArgBuilder};

/// `docker compose` with a caller-chosen subcommand and flags, kept to one project and file.
pub struct ComposeCustomBuilder<'a> {
    cli: &'a DockerCli,
    args: ArgBuilder,
}

impl<'a> ComposeCustomBuilder<'a> {
    pub(crate) fn new(cli: &'a DockerCli, words: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut args = ArgBuilder::cmd(&["compose"]);
        args.push_all(words.into_iter().map(Into::into));
        Self { cli, args }
    }

    pub fn file(mut self, f: impl Into<String>) -> Self {
        self.args.insert_pair(1, "--file", f.into());
        self
    }

    pub fn env_file(mut self, f: impl Into<String>) -> Self {
        self.args.insert_pair(1, "--env-file", f.into());
        self
    }

    pub fn project(mut self, p: impl Into<String>) -> Self {
        self.args.insert_pair(1, "--project-name", p.into());
        self
    }

    pub fn argv(&self) -> Vec<String> {
        self.args.clone().build()
    }

    pub async fn run(self) -> DockerResult<DockerOutput> {
        self.cli.execute(&self.args).await
    }
}
