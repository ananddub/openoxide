use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{ServerMetric, Service, SshKey, User, can_use};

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

/// How the server's Traefik runs: a plain container, or a service of the Swarm the server manages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    Container,
    SwarmService,
}

#[model]
pub struct Server {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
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
    #[default]
    pub proxy_mode: String,
    /// Cached daemon state: `active`, `inactive`, `pending`, `locked` or `error`.
    pub swarm_state: Option<String>,
    /// `manager` or `worker`.
    pub swarm_role: Option<String>,
    /// Links this panel server to its Swarm node.
    pub swarm_node_id: Option<String>,
    pub swarm_cluster_id: Option<String>,
    /// The panel server that runs cluster commands for this node; a manager points at itself.
    pub swarm_manager_server_id: Option<u64>,
    pub swarm_checked_at: Option<Timestamp>,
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

    pub fn swarm_manager(&self) -> bool {
        self.swarm_role.as_deref() == Some("manager")
    }

    /// Whether Traefik reads Swarm services too: on every manager, and wherever it runs as a Swarm service.
    pub fn traefik_swarm_provider(&self) -> bool {
        self.swarm_manager() || self.proxy_runtime() == ProxyMode::SwarmService
    }

    pub fn proxy_runtime(&self) -> ProxyMode {
        match self.proxy_mode.as_str() {
            "swarm_service" => ProxyMode::SwarmService,
            _ => ProxyMode::Container,
        }
    }

    /// The server that runs cluster commands for this one: itself when it is a manager (or in no
    /// Swarm), else the manager it joined through. Failing closed beats sending `stack deploy` to a worker.
    pub async fn control_server(&self) -> Result<Server, String> {
        if self.swarm_manager() || self.swarm_role.is_none() {
            return Ok(self.clone());
        }
        let manager_id = self
            .swarm_manager_server_id
            .filter(|id| *id != self.id)
            .ok_or_else(|| format!("{} is a Swarm worker and its manager is not a panel server.", self.name))?;
        Server::query()
            .filter(Server::id.eq(manager_id) & Server::user_id.eq(self.user_id))
            .first()
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "The Swarm manager of this server no longer exists.".to_string())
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
        can_use(user, server.user_id, server.workspace_id)
    }

    pub fn update(user: &User, server: &Server) -> bool {
        can_use(user, server.user_id, server.workspace_id)
    }

    pub fn delete(user: &User, server: &Server) -> bool {
        can_use(user, server.user_id, server.workspace_id) && server.is_local != Some(true)
    }
}
