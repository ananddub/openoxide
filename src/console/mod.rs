mod agent;
mod serve_all;
mod swarm;
mod update;
mod user;

use std::collections::BTreeSet;

use laravel::schedule::{self, Schedule};

use crate::actions;
use crate::jobs::{
    CheckAgentHeartbeat, OptimizeDatabase, PruneAgentCommands, PruneAuditLogs, PruneDeployments, PruneOrphanLogs,
    PruneQueueTables, PruneScheduleRuns, PruneServerMetrics, PruneServiceAnalytics, ReconcileAgentVersions,
    SyncAccessLogs,
};
use crate::models::{PanelBackup, Schedule as UserSchedule, Server, Service, ServiceBackup, ServiceDomain};
use crate::services::swarm_snapshots;

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule
        .job(CheckAgentHeartbeat)
        .every_fifteen_seconds()
        .name("agent-heartbeat")
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(queue_due_schedules)
        .every_minute()
        .name("user-schedules")
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(queue_due_backups)
        .every_minute()
        .name("service-backups")
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(queue_due_panel_backup)
        .every_minute()
        .name("panel-backup")
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(queue_access_log_syncs)
        .every_minute()
        .name("access-logs")
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(queue_swarm_syncs)
        .every_minute()
        .name("swarm-sync")
        .without_overlapping()
        .on_one_runner();
    schedule
        .call(actions::certificates::renew_due)
        .daily()
        .name("certificate-renewals")
        .without_overlapping()
        .on_one_runner();
    schedule.job(PruneServiceAnalytics).daily().on_one_runner();
    schedule.job(PruneServerMetrics).daily().on_one_runner();
    schedule.job(PruneAuditLogs).daily().on_one_runner();
    schedule.job(PruneDeployments).daily().on_one_runner();
    schedule.job(PruneScheduleRuns).daily().on_one_runner();
    schedule.job(PruneOrphanLogs).daily().on_one_runner();
    schedule.job(PruneQueueTables).daily().on_one_runner();
    schedule.job(OptimizeDatabase).daily().on_one_runner();
    schedule.job(PruneAgentCommands).hourly().on_one_runner();
    schedule.job(ReconcileAgentVersions).hourly().on_one_runner();
}

pub async fn queue_due_schedules() -> laravel::Result<()> {
    let now = laravel::now();
    let enabled = UserSchedule::query()
        .filter(UserSchedule::enabled.eq(true))
        .get()
        .await?;

    for schedule in enabled {
        let timezone = schedule.timezone.as_deref().unwrap_or("UTC");
        if !is_due_in(&schedule.cron_expression, timezone, now.timestamp().as_second()) {
            continue;
        }
        // One schedule still running (409) or failing to queue must not hold back the rest.
        if let Err(error) = actions::schedules::queue_run(schedule.id).await {
            tracing::warn!(schedule_id = schedule.id, %error, "scheduled run was not queued");
        }
    }

    Ok(())
}

pub async fn queue_due_backups() -> laravel::Result<()> {
    let now = laravel::now();
    let enabled = ServiceBackup::query()
        .filter(ServiceBackup::enabled.eq(true))
        .get()
        .await?;

    for backup in enabled {
        if !is_due(&backup.cron_expression, now.timestamp().as_second()) {
            continue;
        }
        if let Err(error) = actions::backups::queue_backup(backup.id).await {
            tracing::warn!(backup_id = backup.id, %error, "scheduled backup was not queued");
        }
    }

    Ok(())
}

pub async fn queue_due_panel_backup() -> laravel::Result<()> {
    let now = laravel::now();
    let Some(backup) = PanelBackup::query()
        .filter(PanelBackup::enabled.eq(true))
        .first()
        .await?
    else {
        return Ok(());
    };
    if is_due(&backup.cron_expression, now.timestamp().as_second())
        && let Err(error) = actions::backups::queue_panel(backup.id).await
    {
        tracing::warn!(%error, "scheduled panel backup was not queued");
    }

    Ok(())
}

/// One sync per server that has a routed service.
pub async fn queue_access_log_syncs() -> laravel::Result<()> {
    let routed: Vec<u64> = ServiceDomain::query()
        .get()
        .await?
        .into_iter()
        .map(|domain| domain.service_id)
        .collect();
    let servers: BTreeSet<u64> = Service::query()
        .filter(Service::id.is_in(routed))
        .get()
        .await?
        .into_iter()
        .filter_map(|service| service.server_id)
        .collect();
    for server_id in servers {
        SyncAccessLogs { server_id }.dispatch().await?;
    }

    Ok(())
}

/// One state refresh per server that has opted into Swarm.
pub async fn queue_swarm_syncs() -> laravel::Result<()> {
    let servers = Server::query().filter(Server::swarm_state.is_not_null()).get().await?;
    for server in servers {
        swarm_snapshots::request(server.id, false).await?;
    }

    Ok(())
}

/// Whether `expression` is a five-field cron expression [`is_due`] can read.
pub fn is_cron(expression: &str) -> bool {
    expression.split_whitespace().count() == 5 && cronexpr::parse_crontab(&format!("{expression} UTC")).is_ok()
}

/// Whether a five-field UTC cron expression matches the minute containing `unix_seconds`.
pub fn is_due(expression: &str, unix_seconds: i64) -> bool {
    is_due_in(expression, "UTC", unix_seconds)
}

/// As `is_due`, reading the expression in an IANA time zone.
pub fn is_due_in(expression: &str, timezone: &str, unix_seconds: i64) -> bool {
    let fields: Vec<&str> = expression.split_whitespace().collect();
    let [minute, hour, day, month, weekday] = fields[..] else {
        return false;
    };
    // As in crontab, restricting both day fields means "either", which `cronexpr` reads as "both".
    let day_fields = if day != "*" && weekday != "*" {
        vec![(day, "*"), ("*", weekday)]
    } else {
        vec![(day, weekday)]
    };
    let Ok(at) = cronexpr::jiff::Timestamp::from_second(unix_seconds - unix_seconds.rem_euclid(60)) else {
        return false;
    };

    day_fields.into_iter().any(|(day, weekday)| {
        cronexpr::parse_crontab(&format!("{minute} {hour} {day} {month} {weekday} {timezone}"))
            .is_ok_and(|crontab| crontab.matches(at).unwrap_or(false))
    })
}
