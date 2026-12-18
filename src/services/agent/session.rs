use std::collections::HashMap;
use std::time::{Duration, Instant};

use laravel::container::Inject;
use laravel::model::{create, update};
use laravel::time::{Dates, Timestamp, ToSpan};
use tokio::task::AbortHandle;

use super::registry::AgentRegistry;
use super::types::{ContainerStat, Metrics, ServiceStat};
use crate::config::agent::Agent;
use crate::events::{AgentRecovered, AgentStatusChanged, ServerMetricsUpdated};
use crate::models::{AgentCommand, AgentCommandStatus, AgentStatus, Server, ServerMetric, ServerStatus, Service};
use crate::services::log_files::{self, LogKind};

/// Renewed on every heartbeat, so only a dead owner lets it lapse.
const COMMAND_LEASE_SECONDS: i64 = 90;
pub(crate) const MAX_OUTPUT_BYTES: usize = 256 * 1024;
const METRIC_ROW_EVERY: Duration = Duration::from_secs(60);
const SERVICE_STATS_EVERY: Duration = Duration::from_secs(15);

pub struct Connection {
    pub version: String,
    pub arch: String,
    pub instance_id: String,
    /// Id `AgentRegistry::register_grpc` gave this link.
    pub link: u64,
}

pub(super) struct Session {
    registry: Inject<AgentRegistry>,
    server: Server,
    connection: Connection,
    pub(super) output: HashMap<u64, String>,
    /// Identifies this link as the owner of the commands it claims.
    owner: String,
    running: HashMap<u64, AbortHandle>,
    heartbeat_written: Instant,
    metric_row_written: Option<Instant>,
    service_stats_written: Option<Instant>,
}

impl Session {
    pub(super) fn new(server: Server, connection: Connection, registry: Inject<AgentRegistry>) -> Self {
        Self {
            registry,
            server,
            connection,
            output: HashMap::new(),
            owner: laravel::str::random(32),
            running: HashMap::new(),
            heartbeat_written: Instant::now(),
            metric_row_written: None,
            service_stats_written: None,
        }
    }

    pub(super) fn server_id(&self) -> u64 {
        self.server.id
    }

    pub(super) fn server(&self) -> &Server {
        &self.server
    }

    pub(super) async fn mark_connected(&mut self) -> laravel::Result<()> {
        let was_alerted = self.server.stale_alerted_at.is_some();
        let server = &mut self.server;

        update!(server {
            agent_status: AgentStatus::Connected,
            agent_connected_at: Some(laravel::now()),
            last_heartbeat_at: Some(laravel::now()),
            agent_version: Some(self.connection.version.clone()),
            agent_arch: Some(self.connection.arch.clone()),
            agent_instance_id: Some(self.connection.instance_id.clone()),
            agent_protocol: "grpc".to_string(),
            stale_alerted_at: None::<laravel::time::Timestamp>,
            agent_error: None::<String>,
            recovery_attempts: 0,
            next_recovery_at: None::<laravel::time::Timestamp>,
            status: ServerStatus::Online,
        })
        .await?;

        let _ = AgentStatusChanged {
            server_id: self.server.id,
            user_id: self.server.user_id,
            status: "connected".into(),
            version: self.server.agent_version.clone(),
        }
        .dispatch()
        .await;

        if was_alerted {
            let _ = AgentRecovered {
                server_id: self.server.id,
                user_id: self.server.user_id,
                server_name: self.server.name.clone(),
            }
            .dispatch()
            .await;
        }

        Ok(())
    }

    pub(super) async fn heartbeat(&mut self, metrics: Metrics) {
        self.registry.record_metrics(self.server.id, metrics.clone());
        self.touch_heartbeat().await;
        self.record_metric_row(&metrics).await;
    }

    /// Liveness only: keeps `last_heartbeat_at` fresh (written at most every `heartbeat_write_every`).
    pub(super) async fn touch_heartbeat(&mut self) {
        let write_every = *laravel::config().section::<Agent>().heartbeat_write_every;

        if self.heartbeat_written.elapsed() >= write_every {
            self.heartbeat_written = Instant::now();
            let server = &mut self.server;
            let result = update!(server {
                last_heartbeat_at: Some(laravel::now()),
                agent_status: AgentStatus::Connected,
                status: ServerStatus::Online,
            })
            .await;
            if let Err(error) = result {
                tracing::warn!(%error, "Could not record agent heartbeat");
            }
        }
    }

    async fn record_metric_row(&mut self, metrics: &Metrics) {
        if self
            .metric_row_written
            .is_none_or(|at| at.elapsed() >= METRIC_ROW_EVERY)
        {
            match store_metrics(self.server.id, metrics).await {
                Ok(_) => self.metric_row_written = Some(Instant::now()),
                Err(error) => tracing::warn!(server_id = self.server.id, %error, "Could not store server metrics"),
            }
        }
        broadcast_metrics(self.server.id, metrics).await;
    }

    /// Caches the latest per-service usage on `services`, for the first paint of a page.
    pub(super) async fn record_service_stats(&mut self, containers: &[ContainerStat]) {
        if self
            .service_stats_written
            .is_some_and(|at| at.elapsed() < SERVICE_STATS_EVERY)
        {
            return;
        }
        self.service_stats_written = Some(Instant::now());

        let stats = aggregate_service_stats(containers);
        let services = Service::query()
            .filter(Service::server_id.eq(self.server.id))
            .get()
            .await
            .unwrap_or_default();

        for mut service in services {
            let service_id = service.id;
            let result = match stats.iter().find(|stat| stat.service_id == service.id) {
                Some(stat) => {
                    update!(service {
                        stats_cpu_percent: Some(stat.cpu_percent),
                        stats_mem_used: Some(clamp(stat.mem_used)),
                        stats_mem_limit: Some(clamp(stat.mem_limit)),
                        stats_at: Some(laravel::now()),
                    })
                    .await
                }
                None if service.stats_at.is_some() => {
                    update!(service {
                        stats_cpu_percent: None::<f64>,
                        stats_mem_used: None::<i64>,
                        stats_mem_limit: None::<i64>,
                        stats_at: None::<laravel::time::Timestamp>,
                    })
                    .await
                }
                None => continue,
            };
            if let Err(error) = result {
                tracing::warn!(service_id, %error, "Could not record service stats");
            }
        }
    }

    /// Moves a pending command to this link; `false` when someone else got there first.
    pub(super) async fn claim(&self, id: u64) -> bool {
        let claimed = update!(
            AgentCommand::query()
                .filter(AgentCommand::id.eq(id) & AgentCommand::status.eq(AgentCommandStatus::Pending))
        {
            status: AgentCommandStatus::Sent,
            owner: Some(self.owner.as_str()),
            lease_until: Some(lease_deadline()),
            sent_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await;
        matches!(claimed, Ok(1))
    }

    pub(super) fn track(&mut self, id: u64, task: AbortHandle) {
        self.running.insert(id, task);
    }

    pub(super) async fn renew_leases(&self) {
        if self.running.is_empty() {
            return;
        }
        let ids: Vec<u64> = self.running.keys().copied().collect();
        let renewed = update!(AgentCommand::query().filter(
            AgentCommand::id.is_in(&ids)
                & AgentCommand::owner.eq(self.owner.as_str())
                & AgentCommand::status.is_in(AgentCommandStatus::IN_FLIGHT)
        ) {
            lease_until: Some(lease_deadline()),
            updated_at: laravel::now(),
        })
        .await;
        if let Err(error) = renewed {
            tracing::warn!(%error, "Could not renew command leases");
        }
    }

    /// Drops the stream of every command whose caller gave up, which makes the host kill it.
    pub(super) async fn stop_cancelled(&mut self) {
        if self.running.is_empty() {
            return;
        }
        let cancelled = AgentCommand::query()
            .filter(AgentCommand::server_id.eq(self.server.id))
            .filter(AgentCommand::owner.eq(self.owner.as_str()))
            .filter(AgentCommand::status.eq(AgentCommandStatus::Cancelling))
            .get()
            .await
            .unwrap_or_default();

        for command in cancelled {
            if let Some(task) = self.running.get(&command.id) {
                task.abort();
            }
            self.finish_command(command.id, 130, Some("Cancelled.".to_string()))
                .await;
        }
    }

    /// The row, while this link still owns it and it has not finished.
    async fn owned_command(&self, id: u64) -> Option<AgentCommand> {
        AgentCommand::query()
            .filter(AgentCommand::id.eq(id) & AgentCommand::owner.eq(self.owner.as_str()))
            .filter(AgentCommand::status.is_in(AgentCommandStatus::IN_FLIGHT))
            .first()
            .await
            .ok()
            .flatten()
    }

    pub(super) async fn flush_output(&mut self) {
        for (id, chunk) in std::mem::take(&mut self.output) {
            let Some(command) = self.owned_command(id).await else {
                continue;
            };
            let output = append_output(Some(&log_files::read(command.log_path.as_deref()).await), &chunk);
            let log_path = match store_output(id, &output).await {
                Ok(path) => path,
                Err(error) => {
                    tracing::warn!(command_id = id, %error, "Could not store command output");
                    continue;
                }
            };
            let status = match command.status {
                AgentCommandStatus::Cancelling => AgentCommandStatus::Cancelling,
                _ => AgentCommandStatus::Running,
            };
            // Matching the status read above keeps a concurrent cancel or expiry from being undone...
            let flushed = update!(AgentCommand::query().filter(
                AgentCommand::id.eq(id)
                    & AgentCommand::owner.eq(self.owner.as_str())
                    & AgentCommand::status.eq(command.status)
            ) {
                status: status,
                log_path: Some(log_path),
                updated_at: laravel::now(),
            })
            .await;
            if let Err(error) = flushed {
                tracing::warn!(command_id = id, %error, "Could not store command output");
            }
        }
    }

    pub(super) async fn finish_command(&mut self, id: u64, exit: i32, error: Option<String>) {
        self.running.remove(&id);
        let tail = self.output.remove(&id).unwrap_or_default();
        let Some(command) = self.owned_command(id).await else {
            return;
        };

        let mut output = append_output(Some(&log_files::read(command.log_path.as_deref()).await), &tail);
        if let Some(error) = &error {
            output = append_output(Some(&output), &format!("\n{error}\n"));
        }
        let log_path = match store_output(id, &output).await {
            Ok(path) => Some(path),
            Err(error) => {
                tracing::warn!(command_id = id, %error, "Could not store command output");
                command.log_path.clone()
            }
        };
        let status = if exit == 0 && error.is_none() {
            AgentCommandStatus::Succeeded
        } else {
            AgentCommandStatus::Failed
        };

        let finished = update!(AgentCommand::query().filter(
            AgentCommand::id.eq(id)
                & AgentCommand::owner.eq(self.owner.as_str())
                & AgentCommand::status.is_in(AgentCommandStatus::IN_FLIGHT)
        ) {
            status: status,
            exit_code: Some(exit),
            log_path: log_path,
            finished_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await;
        if let Err(error) = finished {
            tracing::error!(command_id = id, exit, %error, "Could not record the command result");
        }
    }

    pub(super) async fn finish(&mut self) {
        self.flush_output().await;
        // A replaced link must also settle its own commands; nothing else will receive their results...
        self.fail_in_flight_commands().await;

        if !self.registry.remove_grpc(self.server.id, self.connection.link) {
            return;
        }

        let server = &mut self.server;
        let keep_updating = server.agent_status == AgentStatus::Updating;
        let disconnected = update!(server {
            agent_instance_id: None::<String>,
            agent_status: if keep_updating {
                AgentStatus::Updating
            } else {
                AgentStatus::Disconnected
            },
        })
        .await;
        if let Err(error) = disconnected {
            tracing::error!(server_id = self.server.id, %error, "Could not mark the agent disconnected");
        }

        let _ = AgentStatusChanged {
            server_id: self.server.id,
            user_id: self.server.user_id,
            status: "disconnected".into(),
            version: self.server.agent_version.clone(),
        }
        .dispatch()
        .await;
    }

    async fn fail_in_flight_commands(&mut self) {
        for (id, task) in std::mem::take(&mut self.running) {
            task.abort();
            self.finish_command(id, 1, Some("Agent disconnected.".to_string()))
                .await;
        }
    }
}

fn lease_deadline() -> Timestamp {
    laravel::now().plus(COMMAND_LEASE_SECONDS.seconds()).into()
}

/// Sums container usage per service: `openoxide-svc-{id}` for apps and databases,
/// or the compose project (`{id}`) the container belongs to.
pub fn aggregate_service_stats(containers: &[ContainerStat]) -> Vec<ServiceStat> {
    let mut totals: Vec<ServiceStat> = Vec::new();
    for container in containers {
        let service_id = container
            .name
            .strip_prefix("openoxide-svc-")
            .and_then(|_| crate::services::containers::panel_service_id(&container.name))
            .or_else(|| container.compose_project.as_deref().and_then(|p| p.parse().ok()));
        let Some(service_id) = service_id else { continue };

        match totals.iter_mut().find(|t| t.service_id == service_id) {
            Some(total) => {
                total.cpu_percent += container.cpu_percent;
                total.mem_used += container.mem_used;
                total.mem_limit += container.mem_limit;
            }
            None => totals.push(ServiceStat {
                service_id,
                cpu_percent: container.cpu_percent,
                mem_used: container.mem_used,
                mem_limit: container.mem_limit,
            }),
        }
    }
    totals
}

/// Pushes the sample to every page subscribed to the server's channel.
pub async fn broadcast_metrics(server_id: u64, metrics: &Metrics) {
    let _ = ServerMetricsUpdated {
        server_id,
        cpu_percent: metrics.cpu_percent,
        mem_used: metrics.mem_used,
        mem_total: metrics.mem_total,
        disk_used: metrics.disk_used,
        disk_total: metrics.disk_total,
        load1: metrics.load1,
        containers_running: metrics.containers_running,
        recorded_at: laravel::now().to_string(),
    }
    .dispatch()
    .await;
}

/// The history row; callers throttle it to `METRIC_ROW_EVERY`.
pub async fn store_metrics(server_id: u64, metrics: &Metrics) -> laravel::Result<ServerMetric> {
    create!(ServerMetric {
        server_id,
        cpu_percent: metrics.cpu_percent,
        mem_used: clamp(metrics.mem_used),
        mem_total: clamp(metrics.mem_total),
        disk_used: clamp(metrics.disk_used),
        disk_total: clamp(metrics.disk_total),
        load1: metrics.load1,
        net_rx: clamp(metrics.net_rx),
        net_tx: clamp(metrics.net_tx),
        containers_running: i32::try_from(metrics.containers_running).unwrap_or(i32::MAX),
        recorded_at: laravel::now(),
    })
    .await
}

/// How often a sample becomes a history row, however often samples arrive.
pub const METRIC_ROW_INTERVAL: Duration = METRIC_ROW_EVERY;

fn clamp(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Writes a command's output file and returns the path to record on its row.
async fn store_output(id: u64, output: &str) -> std::io::Result<String> {
    let path = LogKind::AgentCommand.path(id);
    log_files::write(&path, output).await?;
    Ok(path)
}

pub fn append_output(existing: Option<&str>, chunk: &str) -> String {
    let mut output = String::with_capacity(existing.map_or(0, str::len) + chunk.len());
    output.push_str(existing.unwrap_or_default());
    output.push_str(chunk);

    if output.len() > MAX_OUTPUT_BYTES {
        let mut cut = output.len() - MAX_OUTPUT_BYTES;
        while !output.is_char_boundary(cut) {
            cut += 1;
        }
        output.drain(..cut);
    }
    output
}

#[cfg(test)]
#[path = "session_test.rs"]
mod tests;
