use laravel::time::Timestamp;
use laravel::validation::Sometimes;
use serde::Serialize;

use crate::models::{Schedule, ScheduleStatus};

/// A script schedule of the panel host or of one server.
#[laravel::input]
pub struct SaveSchedule {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(64))]
    pub cron_expression: String,
    #[validate(required, max_length(20000))]
    pub script: String,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
    /// Where a global schedule runs: one of the user's servers, or the panel host when blank.
    pub server_id: Option<u64>,
}

fn default_enabled() -> bool {
    true
}

unique_name_per_user!(
    SaveSchedule,
    Schedule,
    "schedule",
    "A schedule with this name already exists."
);

#[derive(Serialize)]
pub struct ScheduleServerOption {
    pub id: u64,
    pub name: String,
    pub host: String,
    pub os_info: Option<String>,
    pub is_local: bool,
}

/// A field the request leaves out keeps its value.
#[laravel::input]
pub struct UpdateSchedule {
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    #[validate(required, max_length(64))]
    pub cron_expression: Sometimes<String>,
    #[validate(required, max_length(20000))]
    pub script: Sometimes<String>,
    pub enabled: Sometimes<bool>,
    pub server_id: Sometimes<Option<u64>>,
}

unique_name_per_user!(
    UpdateSchedule,
    Schedule,
    "schedule",
    "A schedule with this name already exists."
);

/// The latest run of a schedule, which API clients poll until `done`.
#[derive(Serialize)]
pub struct ScheduleRun {
    pub id: u64,
    pub status: Option<ScheduleStatus>,
    pub done: bool,
    pub output: Option<String>,
    pub last_run_at: Option<Timestamp>,
}

impl From<Schedule> for ScheduleRun {
    fn from(s: Schedule) -> Self {
        Self {
            id: s.id,
            status: s.last_status,
            done: s
                .last_status
                .is_none_or(|status| !ScheduleStatus::ACTIVE.contains(&status)),
            output: s.last_output,
            last_run_at: s.last_run_at,
        }
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct SetEnabled {
    pub enabled: bool,
}
