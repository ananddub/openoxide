use laravel::event::Event;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::services::swarm::{SwarmCluster, SwarmOverview};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmAction {
    Init,
    Join,
    Move,
    Leave,
    Promote,
    Demote,
    Update,
    Remove,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmPhase {
    Queued,
    Started,
    Completed,
    Failed,
}

/// Why an operation failed, for clients that react to a specific refusal (for example by offering to force a leave).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmFailureCode {
    HostUnavailable,
    SwarmActive,
    LastManager,
    CurrentNode,
    NodeOffline,
    StatefulServices,
    ManagerUnreachable,
    HostsPanel,
    NoRescheduleTarget,
    DrainFailed,
    NoReachableManager,
    RemoteFailed,
    InvalidInput,
    ServerBusy,
}

/// Progress of one queued Swarm operation, pushed to every open session of the owner.
#[derive(Event)]
#[event(broadcast(name = "swarm.operation", private = "user.{user_id}", immediately))]
pub struct SwarmOperationChanged {
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub operation_id: String,
    pub action: SwarmAction,
    pub phase: SwarmPhase,
    pub server_id: u64,
    pub node_id: Option<String>,
    pub cluster_id: Option<String>,
    pub message: Option<String>,
    pub code: Option<SwarmFailureCode>,
    pub warnings: Vec<String>,
}

impl SwarmFailureCode {
    /// Maps the codes `MoveBlock` and `DemoteBlock` report.
    pub fn from_code(code: &str) -> Self {
        match code {
            "swarm_active" => Self::SwarmActive,
            "hosts_panel" => Self::HostsPanel,
            "stateful_services" => Self::StatefulServices,
            "no_reschedule_target" => Self::NoRescheduleTarget,
            "drain_failed" => Self::DrainFailed,
            "no_reachable_manager" => Self::NoReachableManager,
            _ => Self::RemoteFailed,
        }
    }
}

/// The last Swarm state read for one cluster's answering server.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ClusterSnapshot {
    pub server_id: u64,
    pub overview: Option<SwarmOverview>,
    /// Why the latest read failed; the overview is then the last good one, if any.
    pub error: Option<String>,
    pub synced_at: Option<Timestamp>,
}

/// The Swarm columns of a panel server, so open pages restyle cards without reloading.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SwarmServerState {
    pub id: u64,
    pub swarm_role: Option<String>,
    pub swarm_state: Option<String>,
    pub swarm_node_id: Option<String>,
    pub swarm_cluster_id: Option<String>,
}

/// Fresh Swarm state after a sync or an operation, pushed to every open session of the owner.
/// Clients apply it directly instead of reloading the page.
#[derive(Event)]
#[event(broadcast(name = "swarm.snapshot", private = "user.{user_id}", immediately))]
pub struct SwarmSnapshotsChanged {
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub snapshots: Vec<ClusterSnapshot>,
    pub clusters: Vec<SwarmCluster>,
    pub servers: Vec<SwarmServerState>,
}
