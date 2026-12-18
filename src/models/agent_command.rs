use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::Server;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AgentCommandStatus {
    Pending,
    Sent,
    Running,
    /// The caller gave up; the owning process must stop the host work.
    Cancelling,
    Succeeded,
    Failed,
    Timeout,
}

impl AgentCommandStatus {
    /// Claimed by a web process and possibly still running on the host.
    pub const IN_FLIGHT: [Self; 3] = [Self::Sent, Self::Running, Self::Cancelling];

    pub const FINISHED: [Self; 3] = [Self::Succeeded, Self::Failed, Self::Timeout];

    pub fn is_finished(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Timeout)
    }
}

#[model]
pub struct AgentCommand {
    pub id: u64,
    pub server_id: u64,
    pub requested_by: Option<u64>,
    pub kind: String,
    pub payload: String,
    #[default]
    pub status: AgentCommandStatus,
    pub exit_code: Option<i32>,
    #[serde(skip)]
    pub log_path: Option<String>,
    pub sent_at: Option<Timestamp>,
    #[serde(skip)]
    pub owner: Option<String>,
    #[serde(skip)]
    pub lease_until: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub server: BelongsTo<Server>,
}

impl AgentCommand {
    /// The command output read from its file.
    pub async fn output(&self) -> String {
        crate::services::log_files::read(self.log_path.as_deref()).await
    }
}
