use laravel::prelude::*;

use crate::actions;
use crate::events::AuditRecorded;
use crate::models::{Schedule, SchedulePolicy, User};

pub async fn store(Authenticated(user): Authenticated<User>, schedule: Schedule) -> laravel::Result<Redirect> {
    user.authorize(SchedulePolicy::update, &schedule).await?;

    actions::schedules::cancel_run(schedule.id).await?;

    AuditRecorded::emit(
        &user,
        "schedule.cancelled",
        "deployments",
        "schedule",
        Some(&schedule.name),
        None,
    )
    .await;

    Ok(Redirect::back().with("status", "Schedule run cancelled."))
}
