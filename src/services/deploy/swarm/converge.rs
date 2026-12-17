//! Pure port of Dokploy's `swarm-update.ts`: how long to wait for a rolling update and how to
//! read `docker service inspect` snapshots. No I/O or clock — callers feed snapshots and elapsed time.

use serde_json::Value;

use super::settings::UpdateConfig;

pub const DEFAULT_MONITOR_NS: u64 = 30_000_000_000;
pub const DEFAULT_POLL_INTERVAL_MS: u64 = 1_000;
pub const MIN_UPDATE_TIMEOUT_MS: u64 = 10 * 60 * 1_000;
pub const UPDATE_TIMEOUT_BUFFER_MS: u64 = 60 * 1_000;

pub const SUPERSEDED: &str = "Swarm service update was superseded by another operation";

/// `batches * monitor + (batches - 1) * delay`, defaults as in Dokploy (parallelism 1, monitor 30s).
pub fn phase_timeout_ms(config: Option<&UpdateConfig>, replicas: u64) -> u64 {
    let parallelism = config.and_then(|c| c.parallelism).unwrap_or(1);
    let batches = if parallelism == 0 {
        1
    } else {
        replicas.max(1).div_ceil(parallelism).max(1)
    };
    let monitor_ms = config.and_then(|c| c.monitor).unwrap_or(DEFAULT_MONITOR_NS) / 1_000_000;
    let delay_ms = config.and_then(|c| c.delay).unwrap_or(0) / 1_000_000;
    batches * monitor_ms + (batches - 1) * delay_ms
}

/// Update phase + rollback phase + buffer, never below ten minutes.
pub fn update_timeout_ms(update: Option<&UpdateConfig>, rollback: Option<&UpdateConfig>, replicas: u64) -> u64 {
    let calculated =
        phase_timeout_ms(update, replicas) + phase_timeout_ms(rollback, replicas) + UPDATE_TIMEOUT_BUFFER_MS;
    calculated.max(MIN_UPDATE_TIMEOUT_MS)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    Completed,
    Updating,
    RollbackStarted,
    Paused,
    RollbackPaused,
    RollbackCompleted,
    Other(String),
}

impl UpdateState {
    pub fn parse(state: &str) -> Self {
        match state {
            "completed" => Self::Completed,
            "updating" => Self::Updating,
            "rollback_started" => Self::RollbackStarted,
            "paused" => Self::Paused,
            "rollback_paused" => Self::RollbackPaused,
            "rollback_completed" => Self::RollbackCompleted,
            other => Self::Other(other.to_owned()),
        }
    }

    pub fn is_success(&self) -> bool {
        *self == Self::Completed
    }

    pub fn is_in_progress(&self) -> bool {
        matches!(self, Self::Updating | Self::RollbackStarted)
    }

    pub fn is_failure(&self) -> bool {
        matches!(self, Self::Paused | Self::RollbackPaused | Self::RollbackCompleted)
    }

    pub fn is_rollback(&self) -> bool {
        matches!(
            self,
            Self::RollbackStarted | Self::RollbackPaused | Self::RollbackCompleted
        )
    }

    fn summary(&self) -> &'static str {
        match self {
            Self::RollbackCompleted => "Swarm service update rolled back",
            Self::RollbackPaused => "Swarm service rollback paused",
            _ => "Swarm service update paused",
        }
    }
}

/// The parts of `docker service inspect` the convergence loop reads.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceSnapshot {
    pub version_index: u64,
    pub update_state: Option<String>,
    pub update_message: Option<String>,
    pub update_started_at: Option<String>,
    pub force_update: Option<u64>,
}

impl ServiceSnapshot {
    pub fn from_inspect(inspect: &Value) -> Self {
        let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
        let status = inspect.get("UpdateStatus");
        Self {
            version_index: inspect.pointer("/Version/Index").and_then(Value::as_u64).unwrap_or(0),
            update_state: text(status.and_then(|s| s.get("State"))),
            update_message: text(status.and_then(|s| s.get("Message"))),
            update_started_at: text(status.and_then(|s| s.get("StartedAt"))),
            force_update: inspect
                .pointer("/Spec/TaskTemplate/ForceUpdate")
                .and_then(Value::as_u64),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskInfo {
    pub version_index: u64,
    pub force_update: Option<u64>,
    pub state: String,
    pub err: Option<String>,
    pub message: Option<String>,
    pub exit_code: Option<i64>,
}

impl TaskInfo {
    pub fn from_task(task: &Value) -> Self {
        let text = |pointer: &str| task.pointer(pointer).and_then(Value::as_str).map(str::to_owned);
        Self {
            version_index: task.pointer("/Version/Index").and_then(Value::as_u64).unwrap_or(0),
            force_update: task.pointer("/Spec/ForceUpdate").and_then(Value::as_u64),
            state: text("/Status/State").unwrap_or_default(),
            err: text("/Status/Err"),
            message: text("/Status/Message"),
            exit_code: task.pointer("/Status/ContainerStatus/ExitCode").and_then(Value::as_i64),
        }
    }

    pub fn is_running(&self) -> bool {
        self.state == "running"
    }
}

/// First deploys and global services report no `UpdateStatus`; they are done when every task runs.
pub fn all_tasks_running(tasks: &[TaskInfo]) -> bool {
    !tasks.is_empty() && tasks.iter().all(TaskInfo::is_running)
}

/// True when Swarm reports no rollout to wait for: a new service, an unchanged version, or a bumped
/// version with no `UpdateStatus` (spec-only edit, e.g. `UpdateConfig`, that replaces no task).
pub fn no_rollout_reported(previous_version: u64, snapshot: &ServiceSnapshot) -> bool {
    previous_version == 0 || snapshot.version_index <= previous_version || snapshot.update_state.is_none()
}

/// Newest failed/rejected/orphaned task of this update, as `"<err>, exit code N"`.
pub fn latest_task_failure(tasks: &[TaskInfo], expected_force_update: u64) -> Option<String> {
    let task = tasks
        .iter()
        .filter(|task| {
            task.force_update == Some(expected_force_update)
                && matches!(task.state.as_str(), "failed" | "rejected" | "orphaned")
        })
        .max_by_key(|task| task.version_index)?;
    let detail = [task.err.as_deref(), task.message.as_deref()]
        .into_iter()
        .flatten()
        .find(|text| !text.is_empty());
    let exit = task.exit_code.map(|code| format!("exit code {code}"));
    let parts: Vec<String> = detail.map(str::to_owned).into_iter().chain(exit).collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

/// `"<summary>[: <message>][. Latest task failure: <failure>]"`.
pub fn failure_message(state: &UpdateState, message: Option<&str>, task_failure: Option<&str>) -> String {
    let mut out = state.summary().to_owned();
    if let Some(message) = message.filter(|m| !m.is_empty()) {
        out.push_str(&format!(": {message}"));
    }
    if let Some(failure) = task_failure.filter(|f| !f.is_empty()) {
        out.push_str(&format!(". Latest task failure: {failure}"));
    }
    out
}

pub fn timeout_message(timeout_ms: u64, last_state: &str) -> String {
    let seconds = (timeout_ms as f64 / 1_000.0).round() as u64;
    format!("Swarm service update did not finish within {seconds} seconds (last state: {last_state})")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    /// Keep polling.
    Waiting,
    Completed,
    /// Paused or rolled back; collect the latest task failure and call [`failure_message`].
    Failed {
        state: UpdateState,
        message: Option<String>,
    },
}

/// One rollout's gating state: ignores snapshots from before the update and detects takeovers.
#[derive(Debug, Clone)]
pub struct Tracker {
    pub previous_version: u64,
    pub expected_force_update: u64,
    pub timeout_ms: u64,
    last_state: String,
    operation_started_at: Option<Option<String>>,
}

impl Tracker {
    pub fn new(previous_version: u64, expected_force_update: u64, timeout_ms: u64) -> Self {
        Self {
            previous_version,
            expected_force_update,
            timeout_ms,
            last_state: "pending".into(),
            operation_started_at: None,
        }
    }

    pub fn last_state(&self) -> &str {
        &self.last_state
    }

    pub fn expired(&self, elapsed_ms: u64) -> bool {
        elapsed_ms >= self.timeout_ms
    }

    pub fn timeout_message(&self) -> String {
        timeout_message(self.timeout_ms, &self.last_state)
    }

    /// [`timeout_message`](Self::timeout_message) plus why the tasks kept failing, such as an image
    /// that does not exist, which Swarm retries until the deadline.
    pub fn timeout_message_with(&self, task_failure: Option<&str>) -> String {
        let mut out = self.timeout_message();
        if let Some(failure) = task_failure.filter(|f| !f.is_empty()) {
            out.push_str(&format!(". Latest task failure: {failure}"));
        }
        out
    }

    pub fn observe(&mut self, snapshot: &ServiceSnapshot) -> Result<Observation, &'static str> {
        if snapshot.version_index <= self.previous_version {
            return Ok(Observation::Waiting);
        }
        let state = snapshot.update_state.as_deref();
        self.last_state = state.unwrap_or("pending").to_owned();

        match &self.operation_started_at {
            None => {
                let expected_update = snapshot.force_update == Some(self.expected_force_update);
                let rollback = state.is_some_and(|s| s.starts_with("rollback_"));
                if !expected_update && !rollback {
                    return Err(SUPERSEDED);
                }
                self.operation_started_at = Some(snapshot.update_started_at.clone());
            }
            Some(started) if *started != snapshot.update_started_at => return Err(SUPERSEDED),
            Some(_) => {}
        }

        let Some(state) = state.map(UpdateState::parse) else {
            return Ok(Observation::Waiting);
        };
        if state.is_success() {
            Ok(Observation::Completed)
        } else if state.is_failure() {
            Ok(Observation::Failed {
                state,
                message: snapshot.update_message.clone(),
            })
        } else {
            Ok(Observation::Waiting)
        }
    }
}
