use crate::docker::{DockerCli, DockerExitStatus, DockerOutput, DockerResult, DockerStreamEvent, core::ArgBuilder};
use tokio::sync::mpsc;

pub struct StatsBuilder<'a> {
    pub(crate) cli: &'a DockerCli,
    pub(crate) id: String,
    pub(crate) args: ArgBuilder,
    more_ids: Vec<String>,
}

impl<'a> StatsBuilder<'a> {
    pub(crate) fn new(cli: &'a DockerCli, id: impl Into<String>) -> Self {
        Self {
            cli,
            id: id.into(),
            args: ArgBuilder::default(),
            more_ids: Vec::new(),
        }
    }
    pub fn no_stream(mut self) -> Self {
        self.args.flag("--no-stream");
        self
    }

    /// Adds further containers to the same report.
    pub fn containers(mut self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.more_ids.extend(ids.into_iter().map(Into::into));
        self
    }

    pub fn build_command_args(&self) -> Vec<String> {
        let mut a = ArgBuilder::cmd(&["container", "stats", "--format", "{{json .}}"]);
        a.inherit_meta(&self.args);
        a.push_all(self.args.clone().build());
        a.push(&self.id);
        a.push_all(self.more_ids.clone());
        a.build()
    }

    /// One report as JSON lines; pair with [`no_stream`](Self::no_stream).
    pub async fn run(self) -> DockerResult<DockerOutput> {
        let mut a = ArgBuilder::cmd(&["container", "stats", "--format", "{{json .}}"]);
        a.inherit_meta(&self.args);
        a.push_all(self.args.build());
        a.push(&self.id);
        a.push_all(self.more_ids);
        self.cli.execute(&a).await
    }

    pub async fn stream(self, sender: mpsc::Sender<DockerStreamEvent>) -> DockerResult<DockerExitStatus> {
        let mut a = ArgBuilder::cmd(&["container", "stats", "--format", "{{json .}}"]);
        a.inherit_meta(&self.args);
        a.push_all(self.args.build());
        a.push(&self.id);
        a.push_all(self.more_ids);
        self.cli.execute_stream(&a, sender).await
    }
}
crate::impl_builder_opts!(StatsBuilder);
