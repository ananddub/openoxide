use laravel::validation::{Field, RuleError, Sometimes, ValidationRule};
use serde::Serialize;

use crate::http::dto::schedules::{CronExpression, TimeZoneName};
use crate::models::{CertificateType, DeployMode, Schedule, ScheduleShell, Service, ServiceKind, ServiceStatus};
use crate::services::routing::valid_host;
use crate::services::topology::EdgeKind;

fn default_port() -> i32 {
    3000
}

fn default_path() -> String {
    "/".to_string()
}

fn default_cert_type() -> CertificateType {
    CertificateType::LetsEncrypt
}

fn default_true() -> bool {
    true
}

fn default_protocol() -> String {
    "TCP".to_string()
}

fn default_publish_mode() -> String {
    "HOST".to_string()
}

fn default_mount_type() -> String {
    "volume".to_string()
}

fn default_cron() -> String {
    "0 2 * * *".to_string()
}

fn default_keep_latest() -> i32 {
    7
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreService {
    pub environment_id: Option<u64>,
    pub server_id: Option<u64>,
    #[validate(required, max_length(120))]
    pub name: String,
    pub description: Option<String>,
    pub kind: ServiceKind,
    pub image: Option<String>,
    pub repo_url: Option<String>,
    pub branch: Option<String>,
    pub dockerfile_path: Option<String>,
    pub build_type: Option<String>,
    #[validate(max_length(40))]
    pub runtime: Option<String>,
    pub compose_yaml: Option<String>,
    pub compose_type: Option<String>,
    pub cpu_limit: Option<String>,
    pub memory_limit: Option<String>,
    pub db_kind: Option<String>,
    pub db_name: Option<String>,
    pub db_user: Option<String>,
    pub db_password: Option<String>,
    pub git_provider_id: Option<u64>,
    pub ssh_key_id: Option<u64>,
    pub registry_id: Option<u64>,
    pub install_command: Option<String>,
    pub build_command: Option<String>,
    pub start_command: Option<String>,
    #[serde(default = "default_true")]
    pub auto_deploy: bool,
    #[serde(default = "default_port")]
    pub port: i32,
    pub domain: Option<String>,
    pub env_vars: Option<String>,
    pub sqld_node: Option<String>,
    pub sqld_primary_url: Option<String>,
    #[serde(default)]
    pub enable_namespaces: bool,
}

#[laravel::query]
pub struct DeleteServiceQuery {
    pub remove_volumes: Option<bool>,
}

#[laravel::query]
pub struct ContainerLogsQuery {
    /// One container of a compose project, or one compose service of a Swarm stack.
    pub container: Option<String>,
    /// A Swarm replica, by slot number or task id; every replica's lines when empty.
    pub replica: Option<String>,
}

#[derive(Serialize)]
pub struct ContainerLogsResponse {
    pub logs: String,
}

#[derive(Serialize)]
pub struct RotateWebhookResponse {
    pub token: String,
}

/// Secrets never travel with the page: `ServiceSecrets` serves them on demand.
#[derive(Serialize)]
pub struct ServiceView {
    #[serde(flatten)]
    pub service: Service,
    pub has_env_vars: bool,
    pub has_db_password: bool,
    pub has_webhook_token: bool,
}

impl From<Service> for ServiceView {
    fn from(service: Service) -> Self {
        let has_env_vars = service
            .env_vars_encrypted
            .as_ref()
            .is_some_and(|e| !e.to_string().is_empty());
        let has_db_password = service
            .db_password_encrypted
            .as_ref()
            .is_some_and(|p| !p.to_string().is_empty());
        let has_webhook_token = service.webhook_token_encrypted.is_some();
        Self {
            service,
            has_env_vars,
            has_db_password,
            has_webhook_token,
        }
    }
}

#[derive(Serialize)]
pub struct ServiceSecrets {
    pub env_vars: String,
    pub db_password: String,
}

/// A field the request leaves out keeps its value; one sent empty clears it.
#[laravel::input(fills = Service)]
#[validate(authenticated)]
pub struct UpdateService {
    pub environment_id: Sometimes<Option<u64>>,
    pub server_id: Sometimes<Option<u64>>,
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    pub description: Sometimes<Option<String>>,
    pub kind: Sometimes<ServiceKind>,
    pub image: Sometimes<Option<String>>,
    pub repo_url: Sometimes<Option<String>>,
    /// Sent empty, it falls back to `main`.
    #[fill(skip)]
    pub branch: Sometimes<Option<String>>,
    pub dockerfile_path: Sometimes<Option<String>>,
    pub compose_yaml: Sometimes<Option<String>>,
    pub compose_type: Sometimes<Option<String>>,
    pub cpu_limit: Sometimes<Option<String>>,
    pub memory_limit: Sometimes<Option<String>>,
    pub db_kind: Sometimes<Option<String>>,
    pub db_name: Sometimes<Option<String>>,
    pub db_user: Sometimes<Option<String>>,
    /// Empty keeps the stored password, which the form never shows.
    #[fill(skip)]
    pub db_password: Option<String>,
    pub git_provider_id: Sometimes<Option<u64>>,
    pub ssh_key_id: Sometimes<Option<u64>>,
    pub registry_id: Sometimes<Option<u64>>,
    pub install_command: Sometimes<Option<String>>,
    pub build_command: Sometimes<Option<String>>,
    pub start_command: Sometimes<Option<String>>,
    pub auto_deploy: Sometimes<bool>,
    pub port: Sometimes<i32>,
    pub domain: Sometimes<Option<String>>,
    #[fill(column = "env_vars_encrypted")]
    pub env_vars: Sometimes<Option<String>>,
    pub source_type: Sometimes<Option<String>>,
    pub build_type: Sometimes<Option<String>>,
    pub build_path: Sometimes<Option<String>>,
    pub docker_context_path: Sometimes<Option<String>>,
    pub docker_build_stage: Sometimes<Option<String>>,
    pub railpack_version: Sometimes<Option<String>>,
    pub heroku_version: Sometimes<Option<String>>,
    pub publish_directory: Sometimes<Option<String>>,
    pub is_static_spa: Sometimes<bool>,
    pub command_args: Sometimes<Option<String>>,
    pub watch_paths: Sometimes<Option<String>>,
    pub enable_submodules: Sometimes<bool>,
    pub cpu_reservation: Sometimes<Option<String>>,
    pub memory_reservation: Sometimes<Option<String>>,
    pub replicas: Sometimes<i32>,
    /// `standalone` or `swarm`; switching to Swarm is checked against the server's cluster.
    pub deploy_mode: Sometimes<DeployMode>,
    /// Registry that built images are pushed to when the service runs on more than one node.
    pub swarm_registry_id: Sometimes<Option<u64>>,
    pub external_port: Sometimes<Option<i32>>,
    #[fill(skip)]
    pub clear_external_port: Option<bool>,
    pub external_grpc_port: Sometimes<Option<i32>>,
    pub external_admin_port: Sometimes<Option<i32>>,
    pub sqld_node: Sometimes<String>,
    pub sqld_primary_url: Sometimes<Option<String>>,
    pub enable_namespaces: Sometimes<bool>,
    pub randomize_names: Sometimes<bool>,
    pub randomize_suffix: Sometimes<Option<String>>,
    pub custom_networks: Sometimes<Option<String>>,
    pub detach_default_network: Sometimes<bool>,
    pub healthcheck_path: Sometimes<Option<String>>,
    pub healthcheck_interval: Sometimes<i32>,
    pub healthcheck_timeout: Sometimes<i32>,
    pub healthcheck_retries: Sometimes<i32>,
    pub postgres_config: Sometimes<Option<String>>,
    pub restart_policy: Sometimes<Option<String>>,
    pub stop_grace_period: Sometimes<Option<i32>>,
    pub log_driver: Sometimes<Option<String>>,
    pub container_labels: Sometimes<Option<String>>,
    pub healthcheck_command: Sometimes<Option<String>>,
    pub pull_images: Sometimes<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct InstallTemplate {
    pub environment_id: Option<u64>,
    pub server_id: Option<u64>,
    #[validate(required, max_length(120))]
    pub template_id: String,
    #[validate(required, max_length(120))]
    pub name: String,
    pub description: Option<String>,
    pub compose_yaml: Option<String>,
    pub template_toml: Option<String>,
    pub template_logo: Option<String>,
    /// Values for the template's `[variables]`; a blank one keeps the generated value.
    #[serde(default)]
    pub variables: std::collections::HashMap<String, String>,
    /// Queue the first deployment right after the service is created.
    #[serde(default)]
    pub deploy: bool,
}

/// The proxy leaves any other host out of its rules without saying so.
pub struct Hostname;

impl ValidationRule for Hostname {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|value| value.as_str()) {
            Some(host) if valid_host(host) => Ok(()),
            _ => Err(field.reject("Enter a hostname such as app.example.com, without a scheme, port or path.")),
        }
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct ValidateServiceDomain {
    #[validate(required, max_length(255), Hostname)]
    pub host: String,
    pub server_id: Option<u64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveServiceDomain {
    #[validate(required, max_length(255), Hostname)]
    pub host: String,
    #[serde(default = "default_path")]
    pub path: String,
    #[serde(default = "default_port")]
    pub port: i32,
    #[serde(default)]
    pub https: bool,
    #[serde(default = "default_cert_type")]
    pub certificate_type: CertificateType,
    #[serde(default)]
    pub strip_path: bool,
    pub internal_path: Option<String>,
    pub custom_cert_resolver: Option<String>,
    pub custom_entrypoint: Option<String>,
    #[serde(default)]
    pub middlewares: Vec<String>,
    pub service_name: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveServicePort {
    pub published_port: i32,
    pub target_port: i32,
    #[serde(default = "default_protocol")]
    pub protocol: String,
    #[serde(default = "default_publish_mode")]
    pub publish_mode: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveServiceMount {
    #[serde(default = "default_mount_type")]
    pub mount_type: String,
    #[validate(required, max_length(500))]
    pub source: String,
    #[validate(required, max_length(500))]
    pub target: String,
    pub content: Option<String>,
    #[serde(default)]
    pub read_only: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveServiceRedirect {
    #[validate(required, max_length(500))]
    pub regex: String,
    #[validate(required, max_length(500))]
    pub replacement: String,
    #[serde(default = "default_true")]
    pub permanent: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveServiceSecurity {
    #[validate(required, max_length(120))]
    pub username: String,
    // bcrypt reads no further than 72 bytes.
    #[validate(required, max_length(72))]
    pub password: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateServiceSecurity {
    #[validate(required, max_length(120))]
    pub username: String,
    // Blank keeps the current password.
    #[validate(max_length(72))]
    pub password: Option<String>,
}

/// A text value made of the given characters, not starting with punctuation that a command line or
/// an object key could read as something else.
fn is_word(value: &str, extra: &str, max: usize) -> bool {
    value.len() <= max
        && value.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_')
        && value.chars().all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
}

fn check(field: &Field<'_>, valid: impl Fn(&str) -> bool, message: &'static str) -> Result<(), RuleError> {
    match field.value.and_then(|value| value.as_str()) {
        Some(value) if valid(value) => Ok(()),
        _ => Err(field.reject(message)),
    }
}

/// No dots: retention tells backups apart by everything after the first one.
pub struct BackupFileName;

impl ValidationRule for BackupFileName {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        check(
            field,
            |value| is_word(value, "_-", 64),
            "Use up to 64 letters, numbers, hyphens and underscores.",
        )
    }
}

pub struct KeyPrefix;

impl ValidationRule for KeyPrefix {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        check(
            field,
            |value| {
                value.len() <= 200
                    && !value.starts_with('-')
                    && value.trim_matches('/').split('/').all(|part| {
                        !matches!(part, "" | "." | "..")
                            && part.chars().all(|c| c.is_ascii_alphanumeric() || "._-=".contains(c))
                    })
            },
            "Use folder names of letters, numbers, dots, hyphens and underscores, separated by `/`.",
        )
    }
}

/// The key of an object already in the bucket, which other tools may have named.
pub struct ObjectKey;

impl ValidationRule for ObjectKey {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        check(
            field,
            |value| {
                !value.starts_with(['/', '-'])
                    && !value.chars().any(char::is_control)
                    && value.split('/').all(|part| !matches!(part, "" | "." | ".."))
            },
            "Enter the object's full key inside the bucket.",
        )
    }
}

pub struct DatabaseName;

impl ValidationRule for DatabaseName {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        check(
            field,
            |value| is_word(value, "_-", 64),
            "Use up to 64 letters, numbers, hyphens and underscores.",
        )
    }
}

pub struct ComposeServiceName;

impl ValidationRule for ComposeServiceName {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        check(
            field,
            |value| is_word(value, "_.-", 120),
            "Enter a service name from the compose file.",
        )
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveServiceBackup {
    pub destination_id: Option<u64>,
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required_without(compose_service), max_length(255))]
    pub volume_name: Option<String>,
    #[validate(KeyPrefix)]
    pub prefix: Option<String>,
    #[validate(BackupFileName)]
    pub file_name: Option<String>,
    #[validate(DatabaseName)]
    pub database_name: Option<String>,
    #[validate(ComposeServiceName)]
    pub compose_service: Option<String>,
    #[validate(required_with(compose_service), one_of(["postgres", "mysql", "mariadb", "mongo"]))]
    pub db_type: Option<String>,
    #[validate(max_length(64))]
    pub db_user: Option<String>,
    // Blank keeps the stored password.
    #[validate(max_length(255))]
    pub db_password: Option<String>,
    #[serde(default = "default_cron")]
    #[validate(max_length(64), CronExpression)]
    pub cron_expression: String,
    #[serde(default = "default_keep_latest")]
    #[validate(between(0, 1000))]
    pub keep_latest: i32,
    #[serde(default)]
    pub turn_off: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Everything left out comes from the rule: its last backup, destination, volume and database.
#[laravel::input]
#[validate(authenticated)]
pub struct RestoreServiceBackup {
    pub destination_id: Option<u64>,
    #[validate(max_length(1024), ObjectKey)]
    pub object_key: Option<String>,
    #[validate(max_length(255))]
    pub volume_name: Option<String>,
    #[validate(DatabaseName)]
    pub database_name: Option<String>,
}

#[laravel::query]
pub struct BackupObjectsQuery {
    pub destination_id: Option<u64>,
    #[validate(KeyPrefix)]
    pub folder: Option<String>,
}

#[laravel::input]
pub struct SaveServiceSchedule {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(64), CronExpression)]
    pub cron_expression: String,
    #[validate(max_length(500))]
    pub description: Option<String>,
    #[validate(max_length(64), TimeZoneName)]
    pub timezone: Option<String>,
    #[validate(required, max_length(500))]
    pub command: String,
    #[validate(max_length(120))]
    pub service_name: Option<String>,
    /// Left out, an edited schedule keeps its shell and a new one uses `sh`.
    #[serde(default)]
    pub shell_type: Option<ScheduleShell>,
    /// Swarm services: run in every running replica. Left out, an edited schedule keeps its choice.
    #[serde(default)]
    pub all_replicas: Option<bool>,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

unique_name_per_user!(
    SaveServiceSchedule,
    Schedule,
    "schedule",
    "A schedule with this name already exists."
);

/// An application archive for a Drop service. Saved without an archive, it only changes the build
/// path of the one already uploaded.
#[laravel::input]
#[validate(authenticated)]
pub struct SaveServiceDrop {
    #[validate(max_kilobytes(102400))]
    pub archive: Option<laravel::http::UploadedFile>,
    #[validate(max_length(255))]
    pub drop_build_path: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct BulkServiceAction {
    #[validate(required)]
    pub ids: Vec<u64>,
    #[validate(required, one_of(["deploy", "restart", "stop"]))]
    pub action: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeleteServices {
    #[validate(required)]
    pub ids: Vec<u64>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyDirection {
    Outgoing,
    Incoming,
}

/// A service this one calls (outgoing) or that calls it (incoming), found from environment variable names alone.
#[derive(Serialize)]
pub struct ServiceDependency {
    pub direction: DependencyDirection,
    pub kind: EdgeKind,
    pub env_key: String,
    pub protocol: Option<String>,
    pub port: Option<u16>,
    pub service_id: u64,
    pub name: String,
    pub status: ServiceStatus,
    pub service_kind: ServiceKind,
    pub db_kind: Option<String>,
    pub image: Option<String>,
    pub repo_url: Option<String>,
    pub template_id: Option<String>,
    pub template_logo: Option<String>,
    pub runtime: Option<String>,
    pub compose_yaml: Option<String>,
    pub compose_type: Option<String>,
    pub source_type: Option<String>,
    pub container_id: Option<String>,
    pub server_id: Option<u64>,
    pub server_name: Option<String>,
}
