//! Waiting for a Swarm rollout and undoing an abandoned one; the sibling of the standalone
//! `roll_out`, driven by the pure rules in [`super::converge`].

use std::time::Duration;

use os::docker::DockerCli;
use os::docker::TaskSummary;
use tokio::time::Instant;

use super::converge::{
    DEFAULT_POLL_INTERVAL_MS, Observation, ServiceSnapshot, TaskInfo, Tracker, UpdateState, all_tasks_running,
    failure_message, latest_task_failure, no_rollout_reported, update_timeout_ms,
};
use super::settings::SwarmSettings;
use crate::jobs::deploy_log::DeployLog;
use crate::services::deploy::rollout::Swap;

/// Polls with a task list that never settles are reported as unschedulable after this many.
const UNSCHEDULABLE_POLLS: u32 = 8;

/// What the service looked like before the rollout touched it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Previous {
    pub version: u64,
    pub force_update: u64,
}

impl Previous {
    pub fn is_new(&self) -> bool {
        self.version == 0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Converged {
    pub version: u64,
    pub state: String,
}

pub async fn previous(docker: &DockerCli, service: &str) -> Previous {
    match docker.services().inspect(service).await {
        Ok(inspect) => Previous {
            version: inspect.version.index,
            force_update: inspect.force_update(),
        },
        Err(_) => Previous::default(),
    }
}

fn poll_interval() -> Duration {
    Duration::from_millis(DEFAULT_POLL_INTERVAL_MS)
}

/// The state word of `docker service ps` (`Running 3 seconds ago` -> `running`).
fn state_word(current: &str) -> String {
    current.split_whitespace().next().unwrap_or_default().to_lowercase()
}

pub fn task_info(row: &TaskSummary, expected_force_update: u64) -> TaskInfo {
    let error = row.error.trim();
    TaskInfo {
        version_index: 0,
        // `service ps` cannot say which update created a task; failures shown belong to this one.
        force_update: Some(expected_force_update),
        state: state_word(&row.current_state),
        err: (!error.is_empty()).then(|| error.to_owned()),
        message: None,
        exit_code: None,
    }
}

async fn task_rows(docker: &DockerCli, service: &str) -> Vec<TaskSummary> {
    docker
        .services()
        .ps(service)
        .no_trunc()
        .run_json()
        .await
        .unwrap_or_default()
}

/// Tasks the scheduler still wants running.
fn wanted(rows: &[TaskSummary]) -> Vec<&TaskSummary> {
    rows.iter()
        .filter(|row| row.desired_state.eq_ignore_ascii_case("running"))
        .collect()
}

fn unschedulable(rows: &[TaskSummary]) -> Option<String> {
    wanted(rows)
        .into_iter()
        .find(|row| row.error.contains("no suitable node"))
        .map(|row| row.error.trim().to_owned())
}

/// Blocks until the service converged, rolled back, paused or timed out.
pub async fn wait(
    docker: &DockerCli,
    service: &str,
    settings: &SwarmSettings,
    replicas: u64,
    before: Previous,
    log: &mut DeployLog,
) -> Result<Converged, String> {
    let timeout = update_timeout_ms(
        settings.update_config.as_ref(),
        settings.rollback_config.as_ref(),
        replicas,
    );
    let mut tracker = Tracker::new(before.version, before.force_update, timeout);
    let started = Instant::now();
    let (mut settled, mut stuck, mut reported) = (0u32, 0u32, String::new());

    loop {
        let raw = docker
            .services()
            .inspect_raw(service)
            .await
            .map_err(|e| format!("docker service inspect failed: {e}"))?;
        let snapshot = ServiceSnapshot::from_inspect(&raw);
        let rows = task_rows(docker, service).await;
        let infos: Vec<TaskInfo> = wanted(&rows)
            .into_iter()
            .map(|row| task_info(row, before.force_update))
            .collect();

        let observation = tracker.observe(&snapshot).map_err(str::to_owned)?;
        let progress = format!(
            "{}: {}/{} tasks running",
            snapshot.update_state.as_deref().unwrap_or("pending"),
            infos.iter().filter(|task| task.is_running()).count(),
            replicas.max(infos.len() as u64)
        );
        if progress != reported {
            log.step(format!("Convergence {progress}")).await;
            reported = progress;
        }
        match observation {
            Observation::Completed => {
                return Ok(Converged {
                    version: snapshot.version_index,
                    state: "completed".into(),
                });
            }
            Observation::Failed { state, message } => {
                let every: Vec<TaskInfo> = rows.iter().map(|row| task_info(row, before.force_update)).collect();
                let failure = latest_task_failure(&every, before.force_update);
                return Err(failure_message(&state, message.as_deref(), failure.as_deref()));
            }
            Observation::Waiting => {}
        }

        // First deploys, unchanged stacks and spec-only edits (a bumped version whose tasks need no
        // replacement) never report an `UpdateStatus`; they are done when every task runs.
        let quiet = no_rollout_reported(before.version, &snapshot);
        if quiet && replicas == 0 {
            return Ok(Converged {
                version: snapshot.version_index,
                state: "completed".into(),
            });
        }
        if quiet && all_tasks_running(&infos) && !UpdateState::parse(tracker.last_state()).is_in_progress() {
            settled += 1;
            if settled >= 2 {
                return Ok(Converged {
                    version: snapshot.version_index,
                    state: "completed".into(),
                });
            }
        } else {
            settled = 0;
        }

        if let Some(reason) = unschedulable(&rows) {
            stuck += 1;
            if stuck >= UNSCHEDULABLE_POLLS {
                return Err(format!(
                    "Swarm cannot place a task of {service}: {reason}. Check the placement constraints and node availability."
                ));
            }
        } else {
            stuck = 0;
        }

        if tracker.expired(started.elapsed().as_millis() as u64) {
            let every: Vec<TaskInfo> = rows.iter().map(|row| task_info(row, before.force_update)).collect();
            let failure = latest_task_failure(&every, before.force_update);
            return Err(tracker.timeout_message_with(failure.as_deref()));
        }
        tokio::time::sleep(poll_interval()).await;
    }
}

/// Undoes a rollout that was cancelled or timed out, and says what it did.
pub(crate) async fn abandon(
    docker: &DockerCli,
    stack: &str,
    service: &str,
    swap: &Swap,
) -> Result<Option<&'static str>, String> {
    match swap.stage() {
        Swap::SWARM_FIRST => {
            docker
                .stacks()
                .remove(stack)
                .run()
                .await
                .map_err(|e| format!("docker stack rm failed: {e}"))?;
            Ok(Some("Removed the new Swarm stack"))
        }
        Swap::SWARM_UPDATING => {
            let inspect = docker
                .services()
                .inspect(service)
                .await
                .map_err(|e| format!("docker service inspect failed: {e}"))?;
            let updating = inspect
                .update_status
                .is_some_and(|status| UpdateState::parse(&status.state).is_in_progress());
            if !updating {
                return Ok(None);
            }
            docker
                .services()
                .rollback(service)
                .detach()
                .run()
                .await
                .map_err(|e| format!("docker service rollback failed: {e}"))?;
            Ok(Some("Rolled the Swarm service back to its previous spec"))
        }
        _ => Ok(None),
    }
}

/// A task of a Swarm service as the panel shows it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Task {
    pub id: String,
    pub name: String,
    pub image: String,
    /// Hostname of the node the task is scheduled on.
    pub node: String,
    pub desired_state: String,
    pub current_state: String,
    pub error: String,
}

pub async fn tasks(docker: &DockerCli, service: &str) -> Result<Vec<Task>, String> {
    let rows = docker
        .services()
        .ps(service)
        .no_trunc()
        .run_json()
        .await
        .map_err(|e| format!("docker service ps failed: {e}"))?;
    Ok(rows
        .into_iter()
        .map(|row| Task {
            id: row.id,
            name: row.name,
            image: row.image,
            node: row.node,
            desired_state: row.desired_state,
            current_state: row.current_state,
            error: row.error,
        })
        .collect())
}

/// Polls until `replicas` tasks run or `budget` is spent; `Ok(false)` means still converging.
pub async fn wait_replicas(docker: &DockerCli, service: &str, replicas: u64, budget: Duration) -> Result<bool, String> {
    let started = Instant::now();
    loop {
        let rows = task_rows(docker, service).await;
        let running = wanted(&rows)
            .into_iter()
            .filter(|row| state_word(&row.current_state) == "running")
            .count() as u64;
        if running == replicas && wanted(&rows).len() as u64 == replicas {
            return Ok(true);
        }
        if started.elapsed() >= budget {
            return Ok(false);
        }
        tokio::time::sleep(poll_interval()).await;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RollbackProgress {
    Completed,
    Paused(String),
    /// Budget spent while the rollback was still running.
    Running,
}

/// Waits for an explicit `service rollback`, where `rollback_completed` is the success state.
pub async fn wait_rollback(docker: &DockerCli, service: &str, budget: Duration) -> Result<RollbackProgress, String> {
    let started = Instant::now();
    loop {
        let inspect = docker
            .services()
            .inspect(service)
            .await
            .map_err(|e| format!("docker service inspect failed: {e}"))?;
        if let Some(status) = inspect.update_status {
            match UpdateState::parse(&status.state) {
                UpdateState::RollbackCompleted => return Ok(RollbackProgress::Completed),
                UpdateState::RollbackPaused => return Ok(RollbackProgress::Paused(status.message)),
                _ => {}
            }
        }
        if started.elapsed() >= budget {
            return Ok(RollbackProgress::Running);
        }
        tokio::time::sleep(poll_interval()).await;
    }
}

/// Whether Docker kept a previous spec to roll back to.
pub async fn has_previous_spec(docker: &DockerCli, service: &str) -> Result<bool, String> {
    let raw = docker
        .services()
        .inspect_raw(service)
        .await
        .map_err(|e| format!("docker service inspect failed: {e}"))?;
    Ok(!raw["PreviousSpec"].is_null())
}
