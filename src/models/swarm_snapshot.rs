use laravel::model::model;
use laravel::time::Timestamp;

use crate::services::swarm::SwarmOverview;

/// The latest Swarm state read for one server, kept so `/swarm` renders it before any host is asked.
/// Only structured cluster state lives here, never command output.
#[model(table = "swarm_snapshots")]
pub struct SwarmSnapshot {
    pub id: u64,
    pub server_id: u64,
    #[serde(skip)]
    /// The `SwarmOverview` as JSON.
    pub state: Option<String>,
    pub error: Option<String>,
    pub synced_at: Option<Timestamp>,
    #[serde(skip)]
    pub sync_until: Option<Timestamp>,
}

impl SwarmSnapshot {
    /// The stored overview; `None` before the first successful read.
    pub fn overview(&self) -> Option<SwarmOverview> {
        serde_json::from_str(self.state.as_deref()?).ok()
    }
}
