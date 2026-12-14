use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{ServerMetric, Service, SshKey, User};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ServerStatus {
    Pending,
    Online,
    Offline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ServerTransport {
    Auto,
    Agent,
    Ssh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    Connected,
    Disconnected,
    Updating,
    Unreachable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ProxyStatus {
    NotInstalled,
    Running,
    Stopped,
    Error,
}

#[model]
pub struct Server {
    pub id: u64,
    pub user_id: u64,
    pub is_local: Option<bool>,
    pub ssh_key_id: Option<u64>,
    pub name: String,
    pub host: String,
    #[default]
    pub port: i32,
    #[default]
    pub username: String,
    pub host_fingerprint: Option<String>,
    #[default]
    pub status: ServerStatus,
    pub docker_version: Option<String>,
    pub os_info: Option<String>,
    pub agent_url: Option<String>,
    /// Direct gRPC endpoint of a `host_runner`; empty for hosts that dial the tunnel listener.
    pub grpc_endpoint: Option<String>,
    #[default]
    pub agent_protocol: String,
    #[serde(skip)]
    pub agent_token: Option<Encrypted<String>>,
    pub agent_version: Option<String>,
    #[default]
    pub transport: ServerTransport,
    #[default]
    pub agent_status: AgentStatus,
    pub agent_connected_at: Option<Timestamp>,
    pub last_heartbeat_at: Option<Timestamp>,
    pub agent_arch: Option<String>,
    pub agent_sha256: Option<String>,
    pub agent_desired_version: Option<String>,
    /// A release that was rolled back on this server; automatic updates skip it.
    pub agent_held_version: Option<String>,
    #[serde(skip)]
    pub agent_instance_id: Option<String>,
    pub stale_alerted_at: Option<Timestamp>,
    /// Why the host is not connected (last recovery failure), shown next to the status badge.
    pub agent_error: Option<String>,
    /// Public IPv4 domains must point at; detected automatically and never a private or loopback address.
    pub public_ip: Option<String>,
    #[serde(skip)]
    pub operation_owner: Option<String>,
    #[serde(skip)]
    pub operation_lease_until: Option<Timestamp>,
    #[default]
    #[serde(skip)]
    pub recovery_attempts: i32,
    #[serde(skip)]
    pub next_recovery_at: Option<Timestamp>,
    pub last_checked_at: Option<Timestamp>,
    #[default]
    pub proxy_status: ProxyStatus,
    pub proxy_acme_email: Option<String>,
    #[default]
    pub proxy_https_enabled: bool,
    #[default]
    pub proxy_http_redirect: bool,
    pub proxy_config_yml: Option<String>,
    pub proxy_last_checked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub ssh_key: BelongsTo<Option<SshKey>>,
    #[has_many]
    pub services: HasMany<Service>,
    #[has_many]
    pub metrics: HasMany<ServerMetric>,
}

impl Server {
    pub fn agent_online(&self) -> bool {
        self.agent_status == AgentStatus::Connected
    }

    /// Privileged commands over SSH go through `sudo -n` for every other login.
    pub fn needs_sudo(&self) -> bool {
        self.username != "root"
    }

    /// Rejects a `server_id` input that doesn't name one of the user's servers.
    pub async fn ensure_owned(user_id: u64, server_id: Option<u64>) -> laravel::Result<()> {
        let Some(id) = server_id else {
            return Ok(());
        };
        let owned = Server::query()
            .filter(Server::id.eq(id) & Server::user_id.eq(user_id))
            .exists()
            .await?;
        if !owned {
            laravel::validation::invalid!(server_id => "Selected server was not found.");
        }

        Ok(())
    }
}

pub struct ServerPolicy;

#[policy]
impl ServerPolicy {
    pub fn view(user: &User, server: &Server) -> bool {
        user.id == server.user_id
    }

    pub fn update(user: &User, server: &Server) -> bool {
        user.id == server.user_id
    }

    pub fn delete(user: &User, server: &Server) -> bool {
        user.id == server.user_id && server.is_local != Some(true)
    }
}
