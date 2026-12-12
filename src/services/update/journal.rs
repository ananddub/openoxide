//! The update journal: `current.json` (progress), `hold.json` (the panel stays read-only while a new
//! version is unproven) and `running.json` (which version actually booted).

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Longer than any single step, so only a dead updater lets it lapse.
pub const HOLD_SECONDS: i64 = 1800;
const LAUNCH_SECONDS: i64 = 180;
const SILENT_SECONDS: i64 = 1800;
const AGENTS_SECONDS: i64 = 7200;
const LOG_LINES: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Queued,
    Verifying,
    Stopping,
    BackingUp,
    Activating,
    Migrating,
    Starting,
    Agents,
    RollingBack,
    Completed,
    RolledBack,
    Failed,
}

impl Phase {
    pub fn is_finished(self) -> bool {
        matches!(self, Self::Completed | Self::RolledBack | Self::Failed)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    Pending,
    Updating,
    Updated,
    Current,
    Skipped,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentOutcome {
    pub server_id: u64,
    pub name: String,
    pub state: AgentState,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub at: i64,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub from_version: String,
    pub to_version: String,
    pub phase: Phase,
    pub requested_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    /// Set once the stopped panel's database is safely copied; only then is it ever restored.
    #[serde(default)]
    pub backup_complete: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub log: Vec<Entry>,
    #[serde(default)]
    pub agents: Vec<AgentOutcome>,
}

impl Run {
    pub fn new(from_version: &str, to_version: &str, requested_by: &str) -> Self {
        let now = unix_now();
        Self {
            id: format!("{now}-{:08x}", rand_suffix()),
            from_version: from_version.into(),
            to_version: to_version.into(),
            phase: Phase::Queued,
            requested_by: requested_by.into(),
            created_at: now,
            updated_at: now,
            backup_complete: false,
            error: None,
            log: Vec::new(),
            agents: Vec::new(),
        }
    }

    /// Settles hosts the run will never reach, so they do not read as still waiting.
    pub fn skip_pending_agents(&mut self) {
        for agent in &mut self.agents {
            if matches!(agent.state, AgentState::Pending) {
                agent.state = AgentState::Skipped;
                agent.detail = Some("Left unchanged because the panel update did not complete.".into());
            }
        }
    }

    pub fn note(&mut self, message: impl Into<String>) {
        self.updated_at = unix_now();
        self.log.push(Entry {
            at: self.updated_at,
            message: message.into(),
        });
        if self.log.len() > LOG_LINES {
            self.log.remove(0);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Hold {
    run_id: String,
    expires_at: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Running {
    pub version: String,
    pub started_at: i64,
}

#[derive(Debug)]
pub enum BeginError {
    AlreadyRunning,
    Io(io::Error),
}

#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let dir = std::path::absolute(&dir).unwrap_or(dir);
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn run_dir(&self, id: &str) -> PathBuf {
        self.dir.join("runs").join(id)
    }

    pub fn current(&self) -> Option<Run> {
        read(&self.dir.join("current.json"))
    }

    pub fn save(&self, run: &Run) -> io::Result<()> {
        write(&self.dir.join("current.json"), run)
    }

    /// Records `run` as the only active update; a run whose updater died no longer counts.
    pub fn begin(&self, run: &Run) -> Result<(), BeginError> {
        std::fs::create_dir_all(self.run_dir(&run.id)).map_err(BeginError::Io)?;
        let lock = File::create(self.dir.join("start.lock")).map_err(BeginError::Io)?;
        lock.lock().map_err(BeginError::Io)?;
        if self
            .current()
            .is_some_and(|current| !current.phase.is_finished() && !self.is_abandoned(&current))
        {
            return Err(BeginError::AlreadyRunning);
        }
        self.release_hold().map_err(BeginError::Io)?;
        self.save(run).map_err(BeginError::Io)
    }

    pub fn is_abandoned(&self, run: &Run) -> bool {
        let limit = match run.phase {
            Phase::Queued => LAUNCH_SECONDS,
            Phase::Agents => AGENTS_SECONDS,
            _ => SILENT_SECONDS,
        };
        let beat = modified(&self.run_dir(&run.id).join("heartbeat")).unwrap_or(0);
        unix_now() - run.updated_at.max(beat) > limit
    }

    /// Proof that the updater is still alive during long downloads and health waits.
    pub fn beat(&self, id: &str) -> io::Result<()> {
        std::fs::write(self.run_dir(id).join("heartbeat"), [])
    }

    /// Exclusive for the life of the returned file, so two updaters never drive one run.
    pub fn lock_updater(&self, id: &str) -> io::Result<Option<File>> {
        std::fs::create_dir_all(self.run_dir(id))?;
        let file = File::create(self.run_dir(id).join("updater.lock"))?;
        Ok(file.try_lock().is_ok().then_some(file))
    }

    pub fn hold(&self, run_id: &str) -> io::Result<()> {
        self.hold_until(run_id, unix_now() + HOLD_SECONDS)
    }

    pub fn hold_until(&self, run_id: &str, expires_at: i64) -> io::Result<()> {
        let hold = Hold {
            run_id: run_id.into(),
            expires_at,
        };
        write(&self.dir.join("hold.json"), &hold)
    }

    pub fn release_hold(&self) -> io::Result<()> {
        match std::fs::remove_file(self.dir.join("hold.json")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    pub fn is_held(&self) -> bool {
        read::<Hold>(&self.dir.join("hold.json")).is_some_and(|hold| hold.expires_at > unix_now())
    }

    pub fn holds(&self, run_id: &str) -> bool {
        read::<Hold>(&self.dir.join("hold.json"))
            .is_some_and(|hold| hold.run_id == run_id && hold.expires_at > unix_now())
    }

    pub fn running(&self) -> Option<Running> {
        read(&self.dir.join("running.json"))
    }

    pub fn record_running(&self, version: &str) -> io::Result<()> {
        let running = Running {
            version: version.into(),
            started_at: unix_now(),
        };
        write(&self.dir.join("running.json"), &running)
    }
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX))
}

fn rand_suffix() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.subsec_nanos() ^ std::process::id())
}

fn modified(path: &Path) -> Option<i64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    i64::try_from(at.duration_since(UNIX_EPOCH).ok()?.as_secs()).ok()
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Renamed into place, so readers in other processes never see half a file.
fn write<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let staged = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&staged, serde_json::to_vec(value)?)?;
    std::fs::rename(staged, path)
}
