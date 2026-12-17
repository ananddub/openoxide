use serde::Serialize;

use crate::models::{Server, ServerMetric};

fn default_port() -> i32 {
    22
}

#[derive(Serialize)]
pub struct ServerListing {
    #[serde(flatten)]
    pub server: Server,
    pub cpu_percent: Option<f64>,
    pub memory_percent: Option<f64>,
    pub mem_used: Option<i64>,
    pub mem_total: Option<i64>,
}

impl ServerListing {
    pub fn new(server: Server, metric: Option<ServerMetric>) -> Self {
        let memory = metric.as_ref().filter(|metric| metric.mem_total > 0);
        Self {
            cpu_percent: metric.as_ref().map(|metric| metric.cpu_percent),
            memory_percent: memory.map(|metric| metric.mem_used as f64 / metric.mem_total as f64 * 100.0),
            mem_used: memory.map(|metric| metric.mem_used),
            mem_total: memory.map(|metric| metric.mem_total),
            server,
        }
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreServer {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: i32,
    pub username: Option<String>,
    pub ssh_key_id: u64,
    pub bootstrap_password: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TestServerInput {
    #[validate(required, max_length(255))]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: i32,
    pub username: Option<String>,
    pub ssh_key_id: u64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateServer {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: i32,
    pub username: Option<String>,
    pub ssh_key_id: Option<u64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct OpenTerminalInput {
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    pub shell: Option<String>,
    /// The compose service to open a shell in; only for compose stacks.
    pub service_name: Option<String>,
    /// The Swarm task whose container to open a shell in; the first running one when empty.
    pub task_id: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RunAgentCommand {
    #[validate(required, max_length(32))]
    pub kind: String,
    pub name: Option<String>,
    pub image: Option<String>,
    pub tail: Option<u32>,
    pub url: Option<String>,
    pub dest: Option<String>,
    pub dir: Option<String>,
    pub branch: Option<String>,
}

impl RunAgentCommand {
    /// Only these typed commands can be requested from the browser; there is no raw shell.
    pub fn into_kind(self) -> Result<crate::services::agent::commands::CommandKind, String> {
        use crate::services::agent::commands::CommandKind;

        let name = || {
            self.name
                .clone()
                .filter(|v| !v.is_empty())
                .ok_or("A container name is required.")
        };
        let kind = match self.kind.as_str() {
            "ping" => CommandKind::Ping,
            "docker_ps" => CommandKind::DockerPs,
            "docker_stop" => CommandKind::DockerStop { name: name()? },
            "docker_restart" => CommandKind::DockerRestart { name: name()? },
            "docker_logs" => CommandKind::DockerLogs {
                name: name()?,
                tail: self.tail,
            },
            "docker_run" => CommandKind::DockerRun {
                image: self
                    .image
                    .clone()
                    .filter(|v| !v.is_empty())
                    .ok_or("An image is required.")?,
                name: name()?,
                env: vec![],
                ports: vec![],
                args: vec![],
            },
            "git_pull" => CommandKind::GitPull {
                dir: self
                    .dir
                    .clone()
                    .filter(|v| !v.is_empty())
                    .ok_or("A directory is required.")?,
            },
            "git_clone" => CommandKind::GitClone {
                url: self
                    .url
                    .clone()
                    .filter(|v| !v.is_empty())
                    .ok_or("A repository URL is required.")?,
                dest: self
                    .dest
                    .clone()
                    .filter(|v| !v.is_empty())
                    .ok_or("A destination is required.")?,
                branch: self.branch.clone().filter(|v| !v.is_empty()),
            },
            other => return Err(format!("Unsupported command: {other}")),
        };

        Ok(kind)
    }
}

#[derive(serde::Serialize)]
pub struct LiveContainersResponse {
    pub containers: Vec<crate::services::containers::LiveContainer>,
}
