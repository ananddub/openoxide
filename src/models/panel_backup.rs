use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Destination, ScheduleStatus};

/// The backup of the panel itself. An installation has at most one, set up by its owner.
#[model]
pub struct PanelBackup {
    pub id: u64,
    pub user_id: u64,
    pub destination_id: u64,
    pub prefix: Option<String>,
    #[default]
    pub cron_expression: String,
    #[default]
    pub keep_latest: i32,
    #[default]
    pub enabled: bool,
    /// Uploads `APP_KEY`, without which the database's secrets cannot be read. Only ever encrypted.
    #[default]
    pub include_app_key: bool,
    pub last_status: Option<ScheduleStatus>,
    /// Identifies the queued or running backup, so a superseded job records nothing.
    #[serde(skip)]
    pub run_id: Option<String>,
    pub last_output: Option<String>,
    pub last_object_key: Option<String>,
    pub last_run_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub destination: BelongsTo<Destination>,
}
