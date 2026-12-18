use laravel::model::update;
use laravel::queue::{Attempt, Queueable, job};
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::actions::server_leases;
use crate::config::agent::Agent;
use crate::events::{AgentStale, AgentStatusChanged};
use crate::jobs::setup_server::expire_stale_setups;
use crate::models::{
    AgentCommand, AgentCommandStatus, AgentRelease, AgentStatus, Server, ServerMetric, ServerStatus, SshKey,
};
use crate::services::agent::releases;
use crate::services::{agent, log_files, ssh_agent};

const PENDING_COMMAND_TTL: u64 = 120;
/// For in-flight rows written before commands carried a lease.
const UNLEASED_COMMAND_TTL: u64 = 600;
const UPDATING_GRACE: u64 = 180;
const PRUNE_CHUNK: u64 = 1000;

fn needs_update(server: &Server, release: &AgentRelease) -> bool {
    server.agent_held_version.as_deref() != Some(release.version.as_str())
        && !releases::runs_release(server.agent_version.as_deref(), release)
}

/// Reinstalls `openoxide-host` over SSH (the host cannot replace its own binary); the install verifies
/// that it dials back and rolls back otherwise.
#[derive(Queueable)]
pub struct UpdateAgent {
    pub server_id: u64,
}

#[job(retry_for = 30.minutes(), max_errors = 2, backoff = 30.seconds(), timeout = 5.minutes())]
impl UpdateAgent {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        match server_leases::holding(self.server_id, 330, self.update()).await? {
            Some(result) => result,
            None => {
                attempt.release(1.minutes());
                Ok(())
            }
        }
    }
}

impl UpdateAgent {
    async fn update(&self) -> laravel::Result<()> {
        let mut server = Server::query().find_or_fail(self.server_id).await?;
        let Some(arch) = server.agent_arch.clone() else {
            return Ok(());
        };
        let Some(release) = releases::latest_for(&arch).await? else {
            return Ok(());
        };
        if !needs_update(&server, &release) {
            return Ok(());
        }

        update!(server {
            agent_desired_version: Some(release.version.clone())
        })
        .await?;

        self.update_over_ssh(&mut server).await
    }

    async fn update_over_ssh(&self, server: &mut Server) -> laravel::Result<()> {
        let key_id = server
            .ssh_key_id
            .ok_or_else(|| laravel::abort_with(422, "Server has no SSH key"))?;
        let key = SshKey::query().find_or_fail(key_id).await?;

        let session = ssh_agent::connect(server, &key).await.map_err(laravel::Error::msg)?;
        ssh_agent::install(&session, server, None)
            .await
            .map_err(laravel::Error::msg)?;
        Ok(())
    }
}

/// Queues `UpdateAgent` for every connected or recently seen agent that runs an outdated version.
#[derive(Queueable)]
pub struct ReconcileAgentVersions;

#[job]
impl ReconcileAgentVersions {
    async fn handle(self) -> laravel::Result<()> {
        let servers = Server::query()
            .filter(Server::agent_arch.is_not_null())
            .filter(Server::agent_status.eq(AgentStatus::Connected) | Server::agent_status.eq(AgentStatus::Unreachable))
            .get()
            .await?;

        for server in servers {
            let Some(arch) = server.agent_arch.as_deref() else {
                continue;
            };
            let Some(release) = releases::latest_for(arch).await? else {
                continue;
            };

            if needs_update(&server, &release) {
                UpdateAgent { server_id: server.id }.dispatch().await?;
            }
        }

        Ok(())
    }
}

/// Marks agents that stopped sending heartbeats and queues SSH recovery for each, again with
/// backoff for as long as they stay down.
#[derive(Queueable)]
pub struct CheckAgentHeartbeat;

#[job(timeout = 1.minutes())]
impl CheckAgentHeartbeat {
    async fn handle(self) -> laravel::Result<()> {
        expire_commands().await?;
        expire_stale_setups().await?;

        if agent::panel_is_booting().await {
            return Ok(());
        }

        let due = Server::next_recovery_at.is_null() | Server::next_recovery_at.le(laravel::now());
        let stale = Server::query()
            .filter(Server::agent_connected_at.is_not_null())
            .filter(Server::last_heartbeat_at.lt(agent::stale_cutoff()))
            .filter(due)
            .get()
            .await?;

        for mut server in stale {
            let still_updating = server.agent_status == AgentStatus::Updating
                && server
                    .last_heartbeat_at
                    .is_some_and(|at| at > agent::seconds_ago(UPDATING_GRACE));
            if still_updating {
                continue;
            }

            if server.agent_status != AgentStatus::Unreachable {
                update!(server {
                    agent_status: AgentStatus::Unreachable,
                    agent_error: Some("No heartbeat from the host; trying to recover it over SSH."),
                })
                .await?;
                let _ = AgentStatusChanged {
                    server_id: server.id,
                    user_id: server.user_id,
                    status: "unreachable".into(),
                    version: server.agent_version.clone(),
                }
                .dispatch()
                .await;
            }

            let attempts = server.recovery_attempts.saturating_add(1);
            let retry_at: Timestamp = laravel::now().plus(recovery_backoff(attempts).seconds()).into();
            update!(server {
                recovery_attempts: attempts,
                next_recovery_at: Some(retry_at),
            })
            .await?;
            RecoverAgent { server_id: server.id }.dispatch().await?;
        }

        Ok(())
    }
}

/// Seconds until the next attempt: 5 minutes doubling to an hour. The first step outlasts
/// `RecoverAgent`'s timeout.
fn recovery_backoff(attempts: i32) -> i64 {
    let doublings = attempts.saturating_sub(1).clamp(0, 4);
    (300_i64 << doublings).min(3600)
}

async fn expire_commands() -> laravel::Result<()> {
    update!(AgentCommand::query().filter(
        AgentCommand::status.eq(AgentCommandStatus::Pending)
            & AgentCommand::created_at.lt(agent::seconds_ago(PENDING_COMMAND_TTL))
    ) {
        status: AgentCommandStatus::Timeout,
        finished_at: Some(laravel::now()),
        updated_at: laravel::now(),
    })
    .await?;

    let abandoned = AgentCommand::lease_until.lt(laravel::now())
        | (AgentCommand::lease_until.is_null() & AgentCommand::updated_at.lt(agent::seconds_ago(UNLEASED_COMMAND_TTL)));
    update!(
        AgentCommand::query()
            .filter(AgentCommand::status.is_in(AgentCommandStatus::IN_FLIGHT))
            .filter(abandoned)
    {
        status: AgentCommandStatus::Timeout,
        finished_at: Some(laravel::now()),
        updated_at: laravel::now(),
    })
    .await?;

    Ok(())
}

/// Restarts or reinstalls the host service over SSH and alerts once if the server stays down.
#[derive(Queueable)]
pub struct RecoverAgent {
    pub server_id: u64,
}

#[job(timeout = 4.minutes())]
impl RecoverAgent {
    async fn handle(self) -> laravel::Result<()> {
        // A busy server is skipped; the heartbeat check queues recovery again after its backoff.
        server_leases::holding(self.server_id, 270, self.recover())
            .await?
            .unwrap_or(Ok(()))
    }
}

impl RecoverAgent {
    async fn recover(&self) -> laravel::Result<()> {
        let mut server = Server::query().find_or_fail(self.server_id).await?;
        if agent::is_live(&server) {
            return Ok(());
        }

        let reason = match self.restart_over_ssh(&server).await {
            Ok(()) => {
                let wait = *laravel::config().section::<Agent>().recovery_wait;
                if agent::wait_until_connected(server.id, wait).await {
                    return Ok(());
                }
                "The host service restarted but did not reconnect to the panel (check `journalctl -u openoxide-host` on the host: TLS/certificate errors are logged there)".to_string()
            }
            Err(error) => error,
        };

        mark_down(&mut server, &reason).await
    }

    async fn restart_over_ssh(&self, server: &Server) -> Result<(), String> {
        let key_id = server.ssh_key_id.ok_or("No SSH key is attached for recovery")?;
        let key = SshKey::find(key_id)
            .await
            .map_err(|e| e.to_string())?
            .ok_or("The SSH key no longer exists")?;
        let session = ssh_agent::connect(server, &key).await?;

        // Restarting an outdated binary (e.g. one built before mTLS) would fail the same way forever.
        let outdated = match server.agent_arch.as_deref() {
            Some(arch) => releases::latest_for(arch)
                .await
                .map_err(|e| e.to_string())?
                .is_some_and(|release| needs_update(server, &release)),
            None => false,
        };
        match ssh_agent::service_state(&session, server).await? {
            Some(_) if !outdated => ssh_agent::restart(&session, server, None).await,
            _ => ssh_agent::install(&session, server, None).await.map(drop),
        }
    }
}

async fn mark_down(server: &mut Server, reason: &str) -> laravel::Result<()> {
    update!(server {
        status: ServerStatus::Offline,
        agent_status: AgentStatus::Unreachable,
        agent_error: Some(reason),
    })
    .await?;

    if server.stale_alerted_at.is_some() {
        return Ok(());
    }

    update!(server {
        stale_alerted_at: Some(laravel::now())
    })
    .await?;
    let _ = AgentStale {
        server_id: server.id,
        user_id: server.user_id,
        server_name: server.name.clone(),
        reason: reason.to_string(),
    }
    .dispatch()
    .await;

    Ok(())
}

/// Deletes metric rows older than the retention window in small chunks.
#[derive(Queueable)]
pub struct PruneServerMetrics;

#[job(timeout = 5.minutes())]
impl PruneServerMetrics {
    async fn handle(self) -> laravel::Result<()> {
        let days = u64::from(laravel::config().section::<Agent>().metrics_retention_days);
        let cutoff = agent::seconds_ago(days * 86_400);

        loop {
            let deleted = ServerMetric::query()
                .filter(ServerMetric::recorded_at.lt(cutoff))
                .order_by(ServerMetric::recorded_at.asc())
                .limit(PRUNE_CHUNK)
                .delete()
                .await?;
            if deleted == 0 {
                return Ok(());
            }
        }
    }
}

const EXEC_ROW_TTL_SECONDS: u64 = 2 * 3600;

/// Deletes finished mailbox rows. `exec` rows are the panel's own plumbing, read once by the
/// process that queued them, so they are kept for two hours; requested commands are history.
#[derive(Queueable)]
pub struct PruneAgentCommands;

#[job(timeout = 5.minutes())]
impl PruneAgentCommands {
    async fn handle(self) -> laravel::Result<()> {
        let days = u64::from(laravel::config().section::<Agent>().command_retention_days);
        let history = agent::seconds_ago(days * 86_400);
        let plumbing = agent::seconds_ago((days * 86_400).min(EXEC_ROW_TTL_SECONDS));

        for expired in [
            AgentCommand::kind.eq("exec") & AgentCommand::created_at.lt(plumbing),
            AgentCommand::created_at.lt(history),
        ] {
            loop {
                let chunk = AgentCommand::query()
                    .filter(AgentCommand::status.is_in(AgentCommandStatus::FINISHED))
                    .filter(expired.clone())
                    .order_by(AgentCommand::created_at.asc())
                    .limit(PRUNE_CHUNK)
                    .get()
                    .await?;
                if chunk.is_empty() {
                    break;
                }
                log_files::delete_all(chunk.iter().filter_map(|command| command.log_path.clone()).collect()).await;
                AgentCommand::query()
                    .filter(AgentCommand::id.is_in(chunk.iter().map(|command| command.id).collect::<Vec<_>>()))
                    .delete()
                    .await?;
            }
        }
        Ok(())
    }
}
