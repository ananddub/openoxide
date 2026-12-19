use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::schedules::SaveSchedule;
use crate::jobs::RunSchedule;
use crate::models::{Project, Schedule, ScheduleRunRecord, ScheduleScope, ScheduleStatus, Server, Service, User};
use crate::services::local_server;
use crate::services::log_files::{self, LogKind};

/// The server a schedule runs on: its service's server, its own server, or the panel host, always
/// owned by the schedule's owner.
pub async fn target_server(schedule: &Schedule) -> laravel::Result<Option<Server>> {
    if schedule.scope != ScheduleScope::Service {
        let Some(server_id) = schedule.server_id else {
            return Ok(None);
        };
        return Server::query()
            .filter(Server::id.eq(server_id) & Server::user_id.eq(schedule.user_id))
            .first()
            .await;
    }
    let Some(service_id) = schedule.service_id else {
        return Ok(None);
    };
    let Some(service) = Service::find(service_id).await? else {
        return Ok(None);
    };
    let Some(server_id) = service.server_id else {
        return Ok(None);
    };
    let owns_service = Project::query()
        .filter(Project::id.eq(service.project_id) & Project::user_id.eq(schedule.user_id))
        .exists()
        .await?;
    if !owns_service {
        return Ok(None);
    }

    Server::query()
        .filter(Server::id.eq(server_id) & Server::user_id.eq(schedule.user_id))
        .first()
        .await
}

/// The user's own panel host, which panel schedules run on.
pub async fn panel_server(user: &User) -> laravel::Result<Server> {
    local_server::ensure(user).await?;

    Server::query()
        .filter(Server::user_id.eq(user.id) & Server::is_local.eq(Some(true)))
        .first_or_fail()
        .await
}

/// Where a global schedule runs: one of the user's remote servers, or the panel host when no
/// server (or the host itself) is chosen.
pub async fn script_target(user: &User, server_id: Option<u64>) -> laravel::Result<(ScheduleScope, Server)> {
    let host = panel_server(user).await?;
    let Some(id) = server_id.filter(|id| *id != host.id) else {
        return Ok((ScheduleScope::Panel, host));
    };
    let server = Server::query()
        .filter(Server::id.eq(id) & Server::user_id.eq(user.id))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;

    Ok((ScheduleScope::Server, server))
}

/// Saves a script schedule of the panel host or of `server`.
pub async fn create_script(
    user: &User,
    scope: ScheduleScope,
    server: &Server,
    form: &SaveSchedule,
) -> laravel::Result<Schedule> {
    let schedule = create!(Schedule {
        user_id: user.id,
        workspace_id: user.active_workspace_id,
        scope: scope,
        server_id: Some(server.id),
        name: &form.name,
        cron_expression: &form.cron_expression,
        description: form.description.as_deref(),
        timezone: form.timezone.as_deref(),
        command: "",
        script: Some(form.script.as_str()),
        enabled: form.enabled,
    })
    .await?;

    AuditRecorded::emit(
        user,
        "schedule.created",
        "deployments",
        "schedule",
        Some(&form.name),
        Some(&form.cron_expression),
    )
    .await;

    Ok(schedule)
}

/// The container a saved schedule targets. Blank means the server itself.
pub fn container_target(service_id: Option<u64>, service_name: Option<&str>) -> laravel::Result<Option<&str>> {
    let Some(name) = service_name.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    if service_id.is_none() {
        invalid!(service_name => "Choose a service before choosing its container.");
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || "_.- ".contains(c)) {
        invalid!(service_name => "That is not a container service name.");
    }
    Ok(Some(name))
}

/// Queues a run, answering 409 while one is queued or running.
pub async fn queue_run(schedule_id: u64) -> laravel::Result<()> {
    let schedule = Schedule::query().find_or_fail(schedule_id).await?;
    if target_server(&schedule).await?.is_none() {
        return Err(ApiError::response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "schedule_server_missing",
            "Attach the schedule to a service or server of yours.",
        ));
    }

    db::transaction_with_attempts(3, async |_| {
        // Past the job's timeout an "active" run was lost with its worker and must not block forever...
        let stale = laravel::now() - 15.minutes();
        let claimable = Schedule::last_status.is_null()
            | Schedule::last_status.is_in([
                ScheduleStatus::Succeeded,
                ScheduleStatus::Failed,
                ScheduleStatus::Cancelled,
            ])
            | Schedule::updated_at.lt(stale);
        let run_id = laravel::str::random(32);
        let claimed = update!(Schedule::query().filter(Schedule::id.eq(schedule_id)).filter(claimable) {
            last_status: Some(ScheduleStatus::Queued),
            run_id: Some(run_id.as_str()),
            updated_at: laravel::now(),
        })
        .await?;
        if claimed == 0 {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "schedule_run_in_progress",
                "A run of this schedule is already in progress.",
            ));
        }

        // Only a run lost with its worker can still be active here.
        finish_active_runs(schedule_id, ScheduleStatus::Failed, "The worker running this was lost.").await?;
        create!(ScheduleRunRecord {
            schedule_id: schedule_id,
            run_id: run_id.as_str(),
            status: ScheduleStatus::Queued,
        })
        .await?;
        RunSchedule { schedule_id, run_id }.dispatch().await?;

        Ok(())
    })
    .await
}

/// Cancels the queued or running run; the worker notices and stops the command. Answers 409 when
/// nothing is active.
pub async fn cancel_run(schedule_id: u64) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        let cancelled = update!(Schedule::query()
            .filter(Schedule::id.eq(schedule_id) & Schedule::last_status.is_in(ScheduleStatus::ACTIVE)) {
            last_status: Some(ScheduleStatus::Cancelled),
            last_output: Some("Cancelled."),
            last_run_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await?;
        if cancelled == 0 {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "schedule_not_running",
                "This schedule has no run to cancel.",
            ));
        }
        finish_active_runs(schedule_id, ScheduleStatus::Cancelled, "Cancelled.").await
    })
    .await
}

async fn finish_active_runs(schedule_id: u64, status: ScheduleStatus, output: &str) -> laravel::Result<()> {
    let active = ScheduleRunRecord::query()
        .filter(
            ScheduleRunRecord::schedule_id.eq(schedule_id) & ScheduleRunRecord::status.is_in(ScheduleStatus::ACTIVE),
        )
        .get()
        .await?;
    finish_runs(active, status, None, output).await
}

/// Writes each run's log file and closes the run, unless it already finished.
pub async fn finish_runs(
    runs: Vec<ScheduleRunRecord>,
    status: ScheduleStatus,
    exit_code: Option<i32>,
    output: &str,
) -> laravel::Result<()> {
    for run in runs {
        let path = LogKind::ScheduleRun.path(run.id);
        log_files::write(&path, output).await?;
        update!(ScheduleRunRecord::query().filter(
            ScheduleRunRecord::id.eq(run.id) & ScheduleRunRecord::status.is_in(ScheduleStatus::ACTIVE)
        ) {
            status: status,
            exit_code: exit_code,
            log_path: Some(path.as_str()),
            finished_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await?;
    }

    Ok(())
}
