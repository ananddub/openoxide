//! Data the builders need from the host application. The rows mirror what the host's queries
//! return; flags are stored as `0`/`1` integers.

use crate::utils::ai::AiProviderConfig;
use async_trait::async_trait;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct RepositoryError(pub String);

pub type RepositoryResult<T> = Result<T, RepositoryError>;

#[async_trait]
pub trait NetworkRepository: Send + Sync {
    /// The Docker network name of a managed network.
    async fn docker_network_name(&self, network_id: i64) -> RepositoryResult<String>;
}

#[async_trait]
pub trait ApplicationRepository: NetworkRepository {
    async fn application(&self, application_id: i64) -> RepositoryResult<ApplicationRow>;
    async fn application_domains(&self, application_id: i64) -> RepositoryResult<Vec<DomainRow>>;
    async fn application_mounts(&self, application_id: i64) -> RepositoryResult<Vec<MountRow>>;
    async fn application_patches(&self, application_id: i64) -> RepositoryResult<Vec<PatchRow>>;
    async fn application_ports(&self, application_id: i64) -> RepositoryResult<Vec<PortRow>>;
    async fn application_redirects(&self, application_id: i64) -> RepositoryResult<Vec<RedirectRow>>;
    async fn application_security(&self, application_id: i64) -> RepositoryResult<Vec<SecurityRow>>;
    async fn application_middlewares(&self, application_id: i64) -> RepositoryResult<Vec<MiddlewareRow>>;
    /// The first enabled AI provider of the organization that owns the application.
    async fn application_ai_provider(&self, application_id: i64) -> Option<AiProviderConfig>;
}

#[async_trait]
pub trait ComposeRepository: NetworkRepository {
    async fn compose(&self, compose_id: i64) -> RepositoryResult<ComposeRow>;
    async fn compose_domains(&self, compose_id: i64) -> RepositoryResult<Vec<DomainRow>>;
    async fn compose_mounts(&self, compose_id: i64) -> RepositoryResult<Vec<MountRow>>;
    async fn compose_patches(&self, compose_id: i64) -> RepositoryResult<Vec<PatchRow>>;
}

/// Raw `KEY=value` blocks at each level of the variable hierarchy.
#[async_trait]
pub trait EnvRepository: Send + Sync {
    /// An environment's variables and the id of its project.
    async fn environment_env(&self, environment_id: i64) -> RepositoryResult<(String, i64)>;
    async fn project_env(&self, project_id: i64) -> RepositoryResult<String>;
    async fn service_env(&self, service_id: i64) -> RepositoryResult<String>;
}

/// Remembers the AI-generated Dockerfile that last built a repository.
#[async_trait]
pub trait DockerfileCache: std::fmt::Debug + Send + Sync {
    async fn lookup(&self, signature: &str) -> Option<String>;
    /// Best effort: a failed write only costs a regeneration later.
    async fn store(&self, signature: &str, dockerfile: &str);
}

#[derive(Clone, Default)]
pub struct ApplicationRow {
    pub app_name: String,
    pub source_type: Option<String>,
    pub build_type: Option<String>,
    pub build_args: Option<String>,
    pub build_secrets: Option<String>,
    pub dockerfile: Option<String>,
    pub docker_context_path: Option<String>,
    pub docker_build_stage: Option<String>,
    pub publish_directory: Option<String>,
    pub is_static_spa: Option<i64>,
    pub railpack_version: Option<String>,
    pub enable_submodules: Option<i64>,
    pub build_path: String,
    pub command: Option<String>,
    pub args: Option<String>,
    pub env_var: Option<String>,
    pub clean_cache: Option<i64>,
    /// JSON array of managed network ids or literal network names.
    pub network_ids: String,
    pub detach_rustploy_network: i64,
    pub memory_reservation: Option<String>,
    pub memory_limit: Option<String>,
    pub cpu_reservation: Option<String>,
    pub cpu_limit: Option<String>,
    pub replicas: i64,
    pub health_check_swarm: Option<String>,
    pub placement_swarm: Option<String>,
    pub stop_grace_period_swarm: Option<i64>,
    pub repository: Option<String>,
    pub owner: Option<String>,
    pub branch: Option<String>,
    pub gitlab_repository: Option<String>,
    pub gitlab_owner: Option<String>,
    pub gitlab_branch: Option<String>,
    pub gitea_repository: Option<String>,
    pub gitea_branch: Option<String>,
    pub bitbucket_repository: Option<String>,
    pub bitbucket_owner: Option<String>,
    pub bitbucket_branch: Option<String>,
    pub docker_image: Option<String>,
    pub docker_username: Option<String>,
    pub docker_password: Option<String>,
    pub registry_url: Option<String>,
    pub custom_git_url: Option<String>,
    pub custom_git_branch: Option<String>,
    pub environment_env: String,
    pub project_env: String,
    pub registry_image_prefix: Option<String>,
    pub registry_username: Option<String>,
    pub registry_password: Option<String>,
    pub joined_registry_url: Option<String>,
    pub github_config: Option<String>,
    pub gitlab_config: Option<String>,
    pub bitbucket_config: Option<String>,
    pub gitea_config: Option<String>,
    pub ssh_private_key: Option<String>,
}

#[derive(Clone, Default)]
pub struct ComposeRow {
    pub app_name: String,
    pub source_type: Option<String>,
    pub compose_type: Option<String>,
    pub compose_file: Option<String>,
    pub env_var: Option<String>,
    pub command: String,
    /// JSON array of `{service_name, network_ids, detach_rustploy_network}`.
    pub service_networks: Option<String>,
    pub randomize: Option<i64>,
    pub suffix: Option<String>,
    pub isolated_deployment: Option<i64>,
    pub isolated_deployments_volume: Option<i64>,
    pub repository: Option<String>,
    pub owner: Option<String>,
    pub branch: Option<String>,
    pub gitlab_repository: Option<String>,
    pub gitlab_owner: Option<String>,
    pub gitlab_branch: Option<String>,
    pub gitea_repository: Option<String>,
    pub gitea_branch: Option<String>,
    pub bitbucket_repository: Option<String>,
    pub bitbucket_owner: Option<String>,
    pub bitbucket_branch: Option<String>,
    pub custom_git_url: Option<String>,
    pub custom_git_branch: Option<String>,
    pub enable_submodules: Option<i64>,
    pub compose_path: Option<String>,
    pub environment_env: String,
    pub project_env: String,
    pub github_config: Option<String>,
    pub gitlab_config: Option<String>,
    pub bitbucket_config: Option<String>,
    pub gitea_config: Option<String>,
    pub ssh_private_key: Option<String>,
}

#[derive(Clone, Default)]
pub struct DomainRow {
    pub id: i64,
    pub host: String,
    pub https: i64,
    pub port: Option<i64>,
    pub path: Option<String>,
    pub internal_path: Option<String>,
    pub custom_entrypoint: Option<String>,
    pub service_name: Option<String>,
    pub custom_cert_resolver: Option<String>,
    pub strip_path: i64,
    pub middlewares: String,
    pub certificate_type: String,
}

#[derive(Clone, Default)]
pub struct MountRow {
    pub id: i64,
    pub mount_type: String,
    pub host_path: Option<String>,
    pub volume_name: Option<String>,
    pub content: Option<String>,
    pub mount_path: String,
}

#[derive(Clone, Default)]
pub struct PatchRow {
    pub patch_type: String,
    pub file_path: String,
    pub enabled: i64,
    pub content: String,
}

#[derive(Clone, Default)]
pub struct PortRow {
    pub published_port: i64,
    pub target_port: i64,
    pub protocol: String,
    pub publish_mode: String,
}

#[derive(Clone, Default)]
pub struct RedirectRow {
    pub id: i64,
    pub regex: String,
    pub replacement: String,
    pub permanent: i64,
}

#[derive(Clone, Default)]
pub struct SecurityRow {
    pub username: String,
    pub password: String,
}

#[derive(Clone, Default)]
pub struct MiddlewareRow {
    pub name: String,
    pub middleware_type: String,
    pub enabled: i64,
    pub config: String,
}
