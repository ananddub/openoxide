use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ServerSetupStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
}

impl ServerSetupStatus {
    pub fn is_finished(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed)
    }
}

#[model]
pub struct ServerSetup {
    pub id: u64,
    pub server_id: u64,
    pub user_id: u64,
    #[default]
    pub status: ServerSetupStatus,
    #[serde(skip)]
    pub log_path: Option<String>,
    pub message: Option<String>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl ServerSetup {
    /// The setup output read from its file.
    pub async fn output(&self) -> String {
        crate::services::log_files::read(self.log_path.as_deref()).await
    }
}
