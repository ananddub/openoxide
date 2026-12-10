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
    pub output: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub schedule: BelongsTo<Schedule>,
}
