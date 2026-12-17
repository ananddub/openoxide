use crate::docker::{DockerOutput, DockerResult, client::DockerCli, core::ArgBuilder};

pub struct SwarmLeaveBuilder<'a> {
    cli: &'a DockerCli,
    args: ArgBuilder,
}

impl<'a> SwarmLeaveBuilder<'a> {
    pub(crate) fn new(cli: &'a DockerCli) -> Self {
        Self {
            cli,
            args: ArgBuilder::cmd(&["swarm", "leave"]),
        }
    }

    pub fn force(mut self) -> Self {
        self.args.flag("--force");
        self
    }

    pub async fn run(self) -> DockerResult<DockerOutput> {
        self.cli.execute(&self.args).await
    }
}
crate::impl_builder_opts!(SwarmLeaveBuilder);

impl SwarmLeaveBuilder<'_> {
    /// The command as it would be run, for logs and tests.
    pub fn print(&self) -> String {
        self.args.preview()
    }
}

impl crate::exec::script::IntoCommand for SwarmLeaveBuilder<'_> {
    fn build_str(&self) -> String {
        self.print()
    }
}
