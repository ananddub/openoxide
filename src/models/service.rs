use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{
    Deployment, Project, Schedule, Server, ServiceBackup, ServiceDomain, ServiceMount, ServicePort, ServiceRedirect,
    User, can_use,
};
use crate::services::deploy::swarm::SwarmSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ServiceKind {
    App,
    Compose,
    Database,
}

/// Where a service's workload runs: as containers on one host, or as a Docker Swarm service.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "lowercase")]
pub enum DeployMode {
    #[default]
    Standalone,
    Swarm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStatus {
    Idle,
    Building,
    Running,
    Failed,
    Stopped,
}

#[model]
pub struct Service {
    pub id: u64,
    pub project_id: u64,
    pub environment_id: Option<u64>,
    pub server_id: Option<u64>,
    pub name: String,
    pub description: Option<String>,
    #[default]
    pub kind: ServiceKind,
    pub image: Option<String>,
    pub repo_url: Option<String>,
    #[default]
    pub branch: String,
    pub dockerfile_path: Option<String>,
    pub compose_yaml: Option<String>,
    pub compose_type: Option<String>,
    pub template_id: Option<String>,
    pub template_logo: Option<String>,
    pub cpu_limit: Option<String>,
    pub memory_limit: Option<String>,
    pub db_kind: Option<String>,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    #[serde(skip)]
    pub db_password_encrypted: Option<Encrypted<String>>,
    pub git_provider_id: Option<u64>,
    pub ssh_key_id: Option<u64>,
    #[default]
    pub deploy_mode: DeployMode,
    /// `SwarmSettings` as JSON; only read when `deploy_mode` is `swarm`.
    pub swarm_settings: Option<String>,
    /// Registry that built images are pushed to so every node can pull them.
    pub swarm_registry_id: Option<u64>,
    pub swarm_last_update_state: Option<String>,
    pub swarm_image_digest: Option<String>,
    pub registry_id: Option<u64>,
    pub install_command: Option<String>,
    pub build_command: Option<String>,
    pub start_command: Option<String>,
    #[default]
    pub auto_deploy: bool,
    #[default]
    pub port: i32,
    pub domain: Option<String>,
    #[serde(skip)]
    pub env_vars_encrypted: Option<Encrypted<String>>,
    #[default]
    pub status: ServiceStatus,
    pub container_id: Option<String>,
    pub last_deployed_at: Option<Timestamp>,
    pub source_type: Option<String>,
    pub build_type: Option<String>,
    pub runtime: Option<String>,
    pub build_path: Option<String>,
    /// Where the uploaded archive is kept on the application's storage disk.
    /// Where the uploaded archive is kept on the application's storage disk.
    pub drop_archive_path: Option<String>,
    pub drop_archive_name: Option<String>,
    pub drop_archive_size: Option<i64>,
    /// The one directory the archive unpacks into, which the build starts from.
    pub drop_archive_root: Option<String>,
    pub drop_build_path: Option<String>,
    /// The framework preset id the uploaded archive's manifest files pointed to.
    pub detected_framework: Option<String>,
    pub docker_context_path: Option<String>,
    pub docker_build_stage: Option<String>,
    pub railpack_version: Option<String>,
    pub heroku_version: Option<String>,
    pub publish_directory: Option<String>,
    #[default]
    pub is_static_spa: bool,
    pub command_args: Option<String>,
    pub watch_paths: Option<String>,
    #[default]
    pub enable_submodules: bool,
    pub cpu_reservation: Option<String>,
    pub memory_reservation: Option<String>,
    #[default]
    pub replicas: i32,
    pub external_port: Option<i32>,
    pub external_grpc_port: Option<i32>,
    pub external_admin_port: Option<i32>,
    /// libSQL: `primary`, `replica` or `standalone`.
    #[default]
    pub sqld_node: String,
    pub sqld_primary_url: Option<String>,
    #[default]
    pub enable_namespaces: bool,
    #[default]
    pub randomize_names: bool,
    pub randomize_suffix: Option<String>,
    pub custom_networks: Option<String>,
    #[default]
    pub detach_default_network: bool,
    pub healthcheck_path: Option<String>,
    #[default]
    pub healthcheck_interval: i32,
    #[default]
    pub healthcheck_timeout: i32,
    #[default]
    pub healthcheck_retries: i32,
    pub postgres_config: Option<String>,
    pub restart_policy: Option<String>,
    pub stop_grace_period: Option<i32>,
    pub log_driver: Option<String>,
    pub container_labels: Option<String>,
    pub healthcheck_command: Option<String>,
    #[default]
    pub pull_images: bool,
    #[serde(skip)]
    pub webhook_token_encrypted: Option<Encrypted<String>>,
    pub stats_cpu_percent: Option<f64>,
    pub stats_mem_used: Option<i64>,
    pub stats_mem_limit: Option<i64>,
    pub stats_at: Option<Timestamp>,
    #[default]
    pub analytics_enabled: bool,
    /// Requests logged before this are never counted, however far behind the log reader is.
    pub analytics_enabled_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub project: BelongsTo<Project>,
    #[belongs_to]
    pub server: BelongsTo<Option<Server>>,
    #[has_many]
    pub deployments: HasMany<Deployment>,
    #[has_many]
    pub domains: HasMany<ServiceDomain>,
    #[has_many]
    pub ports: HasMany<ServicePort>,
    #[has_many]
    pub mounts: HasMany<ServiceMount>,
    #[has_many]
    pub redirects: HasMany<ServiceRedirect>,
    #[has_many]
    pub backups: HasMany<ServiceBackup>,
    #[has_many]
    pub schedules: HasMany<Schedule>,
}

impl Service {
    /// Runs on the host's Swarm rather than as a container of its own.
    pub fn on_swarm(&self) -> bool {
        self.deploy_mode == DeployMode::Swarm
    }

    /// A compose service deployed with `docker stack deploy`, so its services run as Swarm tasks.
    pub fn is_stack(&self) -> bool {
        self.kind == ServiceKind::Compose
            && self
                .compose_type
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("stack"))
    }

    /// The stored Swarm settings; empty when none were saved.
    pub fn swarm(&self) -> Result<SwarmSettings, String> {
        match self
            .swarm_settings
            .as_deref()
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
        {
            Some(raw) => SwarmSettings::from_json(raw),
            None => Ok(SwarmSettings::default()),
        }
    }
}

pub struct ServicePolicy;

#[policy]
impl ServicePolicy {
    pub fn view(user: &User, service: &Service) -> bool {
        service
            .project
            .try_loaded()
            .is_some_and(|project| can_use(user, project.user_id, project.workspace_id))
    }

    pub fn update(user: &User, service: &Service) -> bool {
        service
            .project
            .try_loaded()
            .is_some_and(|project| can_use(user, project.user_id, project.workspace_id))
    }

    pub fn delete(user: &User, service: &Service) -> bool {
        service
            .project
            .try_loaded()
            .is_some_and(|project| can_use(user, project.user_id, project.workspace_id))
    }
}
