use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Schedule, ScheduleStatus};

#[model(table = "schedule_runs")]
pub struct ScheduleRunRecord {
    pub id: u64,
    pub schedule_id: u64,
    #[serde(skip)]
    pub run_id: String,
    pub status: ScheduleStatus,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub exit_code: Option<i32>,
    #[serde(skip)]
    pub log_path: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub schedule: BelongsTo<Schedule>,
}

impl ScheduleRunRecord {
    /// The run output read from its file.
    pub async fn output(&self) -> String {
        crate::services::log_files::read(self.log_path.as_deref()).await
    }
}
