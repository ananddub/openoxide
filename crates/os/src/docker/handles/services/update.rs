use crate::docker::{DockerOutput, DockerResult, client::DockerCli, core::ArgBuilder};

/// `--update-order` / `--rollback-order`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateOrder {
    StopFirst,
    StartFirst,
}

impl UpdateOrder {
    fn as_str(self) -> &'static str {
        match self {
            Self::StopFirst => "stop-first",
            Self::StartFirst => "start-first",
        }
    }
}

/// `--update-failure-action`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureAction {
    Pause,
    Continue,
    Rollback,
}

impl FailureAction {
    fn as_str(self) -> &'static str {
        match self {
            Self::Pause => "pause",
            Self::Continue => "continue",
            Self::Rollback => "rollback",
        }
    }
}

// Update
pub struct ServiceUpdateBuilder<'a> {
    cli: &'a DockerCli,
    args: ArgBuilder,
    name: String,
}

impl<'a> ServiceUpdateBuilder<'a> {
    pub(crate) fn new(cli: &'a DockerCli, name: impl Into<String>) -> Self {
        Self {
            cli,
            args: ArgBuilder::cmd(&["service", "update"]),
            name: name.into(),
        }
    }

    pub fn image(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--image", v);
        self
    }
    pub fn replicas(mut self, n: u32) -> Self {
        self.args.pair("--replicas", n.to_string());
        self
    }
    pub fn force(mut self) -> Self {
        self.args.flag("--force");
        self
    }
    pub fn label_add(mut self, k: impl AsRef<str>, v: impl AsRef<str>) -> Self {
        self.args.pair("--label-add", format!("{}={}", k.as_ref(), v.as_ref()));
        self
    }
    pub fn label_rm(mut self, k: impl AsRef<str>) -> Self {
        self.args.pair("--label-rm", k);
        self
    }
    pub fn env_add(mut self, k: impl AsRef<str>, v: impl AsRef<str>) -> Self {
        self.args.pair("--env-add", format!("{}={}", k.as_ref(), v.as_ref()));
        self
    }
    pub fn env_rm(mut self, k: impl AsRef<str>) -> Self {
        self.args.pair("--env-rm", k);
        self
    }
    pub fn limit_memory(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--limit-memory", v);
        self
    }
    pub fn update_parallelism(mut self, n: u32) -> Self {
        self.args.pair("--update-parallelism", n.to_string());
        self
    }
    pub fn update_delay(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--update-delay", v);
        self
    }
    pub fn update_order(mut self, order: UpdateOrder) -> Self {
        self.args.pair("--update-order", order.as_str());
        self
    }
    pub fn update_failure_action(mut self, action: FailureAction) -> Self {
        self.args.pair("--update-failure-action", action.as_str());
        self
    }
    pub fn rollback_order(mut self, order: UpdateOrder) -> Self {
        self.args.pair("--rollback-order", order.as_str());
        self
    }
    pub fn rollback_parallelism(mut self, n: u32) -> Self {
        self.args.pair("--rollback-parallelism", n.to_string());
        self
    }
    pub fn rollback_delay(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--rollback-delay", v);
        self
    }
    pub fn network_add(mut self, network: impl AsRef<str>) -> Self {
        self.args.pair("--network-add", network);
        self
    }
    pub fn network_rm(mut self, network: impl AsRef<str>) -> Self {
        self.args.pair("--network-rm", network);
        self
    }
    pub fn constraint_add(mut self, constraint: impl AsRef<str>) -> Self {
        self.args.pair("--constraint-add", constraint);
        self
    }
    pub fn constraint_rm(mut self, constraint: impl AsRef<str>) -> Self {
        self.args.pair("--constraint-rm", constraint);
        self
    }
    pub fn limit_cpu(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--limit-cpu", v);
        self
    }
    pub fn reserve_cpu(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--reserve-cpu", v);
        self
    }
    pub fn reserve_memory(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--reserve-memory", v);
        self
    }
    pub fn health_cmd(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--health-cmd", v);
        self
    }
    pub fn health_interval(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--health-interval", v);
        self
    }
    pub fn health_timeout(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--health-timeout", v);
        self
    }
    pub fn health_retries(mut self, n: u32) -> Self {
        self.args.pair("--health-retries", n.to_string());
        self
    }
    pub fn health_start_period(mut self, v: impl AsRef<str>) -> Self {
        self.args.pair("--health-start-period", v);
        self
    }
    /// Forward the control node's registry credentials so workers can pull the image.
    pub fn with_registry_auth(mut self) -> Self {
        self.args.flag("--with-registry-auth");
        self
    }
    /// Return once the update is accepted instead of waiting for convergence.
    pub fn detach(mut self) -> Self {
        self.args.flag("--detach");
        self
    }
    /// The arguments exactly as `docker` receives them, one element per argument.
    pub fn argv(&self) -> Vec<String> {
        let mut args = self.args.clone();
        args.push(&self.name);
        args.build()
    }
    pub async fn run(mut self) -> DockerResult<DockerOutput> {
        self.args.push(&self.name);
        self.cli.execute(&self.args).await
    }
}
crate::impl_builder_opts!(ServiceUpdateBuilder);

// Scale
pub struct ServiceScaleBuilder<'a> {
    cli: &'a DockerCli,
    args: ArgBuilder,
}

impl<'a> ServiceScaleBuilder<'a> {
    pub(crate) fn new(cli: &'a DockerCli) -> Self {
        Self {
            cli,
            args: ArgBuilder::cmd(&["service", "scale"]),
        }
    }

    /// Returns once the new replica count is accepted instead of waiting for convergence.
    pub fn detach(mut self) -> Self {
        self.args.flag("--detach");
        self
    }

    pub fn service(mut self, name: impl AsRef<str>, replicas: u32) -> Self {
        self.args.push(format!("{}={}", name.as_ref(), replicas));
        self
    }

    pub async fn run(self) -> DockerResult<DockerOutput> {
        self.cli.execute(&self.args).await
    }
}
crate::impl_builder_opts!(ServiceScaleBuilder);

// Rollback
pub struct ServiceRollbackBuilder<'a> {
    cli: &'a DockerCli,
    args: ArgBuilder,
    name: String,
}

impl<'a> ServiceRollbackBuilder<'a> {
    pub(crate) fn new(cli: &'a DockerCli, name: impl Into<String>) -> Self {
        Self {
            cli,
            args: ArgBuilder::cmd(&["service", "rollback"]),
            name: name.into(),
        }
    }

    /// Return once the rollback is accepted instead of waiting for convergence.
    pub fn detach(mut self) -> Self {
        self.args.flag("--detach");
        self
    }

    pub async fn run(mut self) -> DockerResult<DockerOutput> {
        self.args.push(&self.name);
        self.cli.execute(&self.args).await
    }
}
crate::impl_builder_opts!(ServiceRollbackBuilder);

// IntoCommand Impls
impl crate::exec::script::IntoCommand for ServiceUpdateBuilder<'_> {
    fn build_str(&self) -> String {
        let mut a = self.args.clone();
        a.push(&self.name);
        a.preview()
    }
}

impl crate::exec::script::IntoCommand for ServiceScaleBuilder<'_> {
    fn build_str(&self) -> String {
        self.args.preview()
    }
}

impl crate::exec::script::IntoCommand for ServiceRollbackBuilder<'_> {
    fn build_str(&self) -> String {
        let mut a = self.args.clone();
        a.push(&self.name);
        a.preview()
    }
}
