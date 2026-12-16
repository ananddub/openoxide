//! What a deployment does on a host; `jobs::deploy_service` decides when it runs.

pub mod archive;
pub mod detect;
mod dump;
mod engine;
mod execute;
mod options;
mod plan;
mod registry;
mod remove;
mod rollout;
mod secrets;
mod source;
mod stack;
mod stream;

pub use dump::DatabaseDump;
pub use engine::sqld_error;
pub use options::{
    Healthcheck, LOG_DRIVERS, RESTART_POLICIES, RuntimeOptions, apply_options, is_file_name, is_volume_name,
    parse_labels, parse_networks,
};
pub use plan::{
    ComposePlan, ComposeSource, ContainerPlan, DeployPlan, DropSource, Publish, Released, compose_error,
    compose_includes, compose_plan, compose_service_names, container_name, data_dir, memory_limit, plan_deploy,
};
pub use registry::RegistryLogin;
pub use remove::remove_from_host;
pub use rollout::{Readiness, readiness};
pub use secrets::merge_env;
pub use source::{RepositoryAuth, app_auth, clone_auth, repository_aliases, repository_auth};
pub use stack::{is_stale_network_error, restart_stack, stack_containers, stack_env, stack_logs, stack_services};

pub(crate) use execute::{docker_login, execute, registry_sign_in, released};
pub(crate) use rollout::{Swap, abandon_rollout};
pub(crate) use secrets::{generate_password, needs_password, secret_values};
pub(crate) use source::resolve_auth;
