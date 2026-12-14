use laravel::time::Timestamp;
use laravel::validation::{Field, RuleError, Sometimes, ValidationRule};
use serde::Serialize;

use crate::models::{Schedule, ScheduleStatus};

/// An expression the scheduler cannot read would save and then never run.
pub struct CronExpression;

impl ValidationRule for CronExpression {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let expression = field.value.and_then(|value| value.as_str()).unwrap_or_default();
        let fields: Vec<&str> = expression.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields[..] else {
            return Err(field.reject("Enter five cron fields: minute hour day month weekday."));
        };
        let crontab = format!("{minute} {hour} {day} {month} {weekday} UTC");
        cronexpr::parse_crontab(&crontab)
            .map(drop)
            .map_err(|_| field.reject("That is not a valid cron expression."))
    }
}

pub struct TimeZoneName;

impl ValidationRule for TimeZoneName {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        match field.value.and_then(|value| value.as_str()) {
            Some(name) if !name.is_empty() && cronexpr::jiff::tz::TimeZone::get(name).is_err() => {
                Err(field.reject("Choose a time zone such as Europe/Berlin."))
            }
            _ => Ok(()),
        }
    }
}

/// A script schedule of the panel host or of one server.
#[laravel::input]
pub struct SaveSchedule {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(64), CronExpression)]
    pub cron_expression: String,
    #[validate(max_length(500))]
    pub description: Option<String>,
    #[validate(max_length(64), TimeZoneName)]
    pub timezone: Option<String>,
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
    #[validate(required, max_length(64), CronExpression)]
    pub cron_expression: Sometimes<String>,
    #[validate(max_length(500))]
    pub description: Sometimes<Option<String>>,
    #[validate(max_length(64), TimeZoneName)]
    pub timezone: Sometimes<Option<String>>,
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
