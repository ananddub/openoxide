use crate::docker::{DockerCli, DockerOutput, DockerResult, core::ArgBuilder};

pub mod socat;

pub use copy::ContainerCopyBuilder;
pub use create::ContainerCreate;
pub use exec::{ExecBuilder, ShellKind};
pub use lifecycle::{
    ContainerKillBuilder, ContainerPauseBuilder, ContainerPortBuilder, ContainerRemoveBuilder, ContainerRenameBuilder,
    ContainerRestartBuilder, ContainerRmBuilder, ContainerStartBuilder, ContainerStopBuilder, ContainerTopBuilder,
    ContainerUnpauseBuilder, ContainerUpdateBuilder, ContainerWaitBuilder,
};
pub use logs::LogsBuilder;
pub use prune::ContainerPrune;
pub use query::{ContainerQuery, RestartPolicy};
pub use resource::ContainerResource;
pub use socat::{
    ContainerExec, ContainerExecState, ContainerSocketExecStream, ContainerSocketStreamBuilder, ExecEvent, ExecInput,
    resize_container_exec,
};
pub use stats::StatsBuilder;

pub struct ContainerHandle<'a>(pub(crate) &'a DockerCli);

impl<'a> ContainerHandle<'a> {
    pub fn ps(&self) -> ContainerQuery<'_> {
        ContainerQuery::new(self.0)
    }
    pub fn create(&self, image: impl Into<String>) -> ContainerCreate<'_> {
        ContainerCreate::new(self.0, image)
    }
    pub fn exec(&self, id: impl Into<String>) -> ExecBuilder<'_> {
        ExecBuilder::new(self.0, id)
    }
    pub fn socket_stream(&self, id: impl Into<String>) -> ContainerSocketStreamBuilder<'_> {
        ContainerSocketStreamBuilder::new(self.0, id)
    }
    pub fn logs(&self, id: impl Into<String>) -> LogsBuilder<'_> {
        LogsBuilder::new(self.0, id)
    }
    pub fn stats(&self, id: impl Into<String>) -> StatsBuilder<'_> {
        StatsBuilder::new(self.0, id)
    }
    pub fn prune(&self) -> ContainerPrune<'_> {
        ContainerPrune::new(self.0)
    }

    pub fn start(&self, id: impl Into<String>) -> ContainerStartBuilder<'_> {
        ContainerStartBuilder::new(self.0, id)
    }
    pub fn stop(&self, id: impl Into<String>) -> ContainerStopBuilder<'_> {
        ContainerStopBuilder::new(self.0, id)
    }
    pub fn restart(&self, id: impl Into<String>) -> ContainerRestartBuilder<'_> {
        ContainerRestartBuilder::new(self.0, id)
    }
    pub fn pause(&self, id: impl Into<String>) -> ContainerPauseBuilder<'_> {
        ContainerPauseBuilder::new(self.0, id)
    }
    pub fn unpause(&self, id: impl Into<String>) -> ContainerUnpauseBuilder<'_> {
        ContainerUnpauseBuilder::new(self.0, id)
    }
    pub fn kill(&self, id: impl Into<String>) -> ContainerKillBuilder<'_> {
        ContainerKillBuilder::new(self.0, id)
    }
    pub fn rm(&self, id: impl Into<String>) -> ContainerRmBuilder<'_> {
        ContainerRmBuilder::new(self.0, id)
    }
    pub fn rename(&self, id: impl Into<String>, name: impl Into<String>) -> ContainerRenameBuilder<'_> {
        ContainerRenameBuilder::new(self.0, id, name)
    }
    pub fn update(&self, id: impl Into<String>) -> ContainerUpdateBuilder<'_> {
        ContainerUpdateBuilder::new(self.0, id)
    }
    pub fn wait(&self, id: impl Into<String>) -> ContainerWaitBuilder<'_> {
        ContainerWaitBuilder::new(self.0, id)
    }
    pub fn port(&self, id: impl Into<String>) -> ContainerPortBuilder<'_> {
        ContainerPortBuilder::new(self.0, id)
    }
    pub fn top(&self, id: impl Into<String>) -> ContainerTopBuilder<'_> {
        ContainerTopBuilder::new(self.0, id)
    }
    pub fn inspect_cmd(&self, id: impl Into<String>) -> ContainerInspectBuilder<'_> {
        ContainerInspectBuilder::new(self.0, id)
    }
    pub async fn inspect(&self, id: impl AsRef<str>) -> DockerResult<crate::docker::ContainerInspect> {
        let out = self.0.run(["container", "inspect", id.as_ref()]).await?;
        let mut json: Vec<crate::docker::ContainerInspect> = serde_json::from_str(&out.stdout)?;
        Ok(json.pop().unwrap_or_default())
    }

    pub async fn inspect_raw(&self, id: impl AsRef<str>) -> DockerResult<serde_json::Value> {
        let out = self.0.run(["container", "inspect", id.as_ref()]).await?;
        let mut json: Vec<serde_json::Value> = serde_json::from_str(&out.stdout)?;
        Ok(json.pop().unwrap_or_default())
    }
}

pub struct ContainerInspectBuilder<'a> {
    cli: &'a DockerCli,
    id: String,
    args: ArgBuilder,
    more_ids: Vec<String>,
}

impl<'a> ContainerInspectBuilder<'a> {
    pub(crate) fn new(cli: &'a DockerCli, id: impl Into<String>) -> Self {
        Self {
            cli,
            id: id.into(),
            args: ArgBuilder::cmd(&["container", "inspect"]),
            more_ids: Vec::new(),
        }
    }

    /// Renders each container through a Go template instead of JSON.
    pub fn format(mut self, template: impl AsRef<str>) -> Self {
        self.args.pair("--format", template);
        self
    }

    /// Adds further containers to the same call.
    pub fn containers(mut self, ids: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.more_ids.extend(ids.into_iter().map(Into::into));
        self
    }

    pub async fn run(mut self) -> DockerResult<DockerOutput> {
        self.args.push(&self.id);
        self.args.push_all(self.more_ids);
        self.cli.execute(&self.args).await
    }
}

crate::impl_builder_opts!(ContainerInspectBuilder);

impl crate::exec::script::IntoCommand for ContainerInspectBuilder<'_> {
    fn build_str(&self) -> String {
        let mut args = self.args.clone();
        args.push(&self.id);
        args.push_all(self.more_ids.clone());
        args.preview()
    }
}

pub mod copy;
pub mod create;
pub mod exec;
pub mod lifecycle;
pub mod logs;
pub mod prune;
pub mod query;
pub mod resource;
pub mod stats;
#[cfg(test)]
pub mod tests;
