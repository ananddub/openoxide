use laravel::db::{self, Driver, col};
use laravel::queue::{Queueable, job};
use laravel::time::{Timestamp, ToSpan};

use crate::config::retention::Retention;
use crate::models::{AuditLog, Deployment, DeploymentStatus, ScheduleRunRecord, Service};
use crate::services::log_files;

const PRUNE_CHUNK: u64 = 1000;

fn cutoff(days: u32) -> Option<Timestamp> {
    (days > 0).then(|| (laravel::now() - (i64::from(days) * 24).hours()).into())
}

#[derive(Queueable)]
pub struct PruneAuditLogs;

#[job(timeout = 5.minutes())]
impl PruneAuditLogs {
    async fn handle(self) -> laravel::Result<()> {
        let Some(cutoff) = cutoff(laravel::config().section::<Retention>().audit_log_days) else {
            return Ok(());
        };

        loop {
            let deleted = AuditLog::query()
                .filter(AuditLog::created_at.lt(cutoff))
                .order_by(AuditLog::created_at.asc())
                .limit(PRUNE_CHUNK)
                .delete()
                .await?;
            if deleted == 0 {
                return Ok(());
            }
        }
    }
}

/// Deletes old finished deployments, keeping each service's newest one however old it is.
#[derive(Queueable)]
pub struct PruneDeployments;

#[job(timeout = 5.minutes())]
impl PruneDeployments {
    async fn handle(self) -> laravel::Result<()> {
        let Some(cutoff) = cutoff(laravel::config().section::<Retention>().deployment_days) else {
            return Ok(());
        };

        for service in Service::query().get().await? {
            let Some(newest) = Deployment::query()
                .filter(Deployment::service_id.eq(service.id))
                .order_by(Deployment::id.desc())
                .first()
                .await?
            else {
                continue;
            };
            loop {
                let chunk = Deployment::query()
                    .filter(Deployment::service_id.eq(service.id))
                    .filter(Deployment::id.lt(newest.id))
                    .filter(Deployment::created_at.lt(cutoff))
                    .filter(Deployment::status.is_in([
                        DeploymentStatus::Succeeded,
                        DeploymentStatus::Failed,
                        DeploymentStatus::Cancelled,
                    ]))
                    .order_by(Deployment::id.asc())
                    .limit(PRUNE_CHUNK)
                    .get()
                    .await?;
                if chunk.is_empty() {
                    break;
                }
                log_files::delete_all(
                    chunk
                        .iter()
                        .filter_map(|deployment| deployment.log_path.clone())
                        .collect(),
                )
                .await;
                Deployment::query()
                    .filter(Deployment::id.is_in(chunk.iter().map(|deployment| deployment.id).collect::<Vec<_>>()))
                    .delete()
                    .await?;
            }
        }
        Ok(())
    }
}

/// Deletes old schedule run output.
#[derive(Queueable)]
pub struct PruneScheduleRuns;

#[job(timeout = 5.minutes())]
impl PruneScheduleRuns {
    async fn handle(self) -> laravel::Result<()> {
        let Some(cutoff) = cutoff(laravel::config().section::<Retention>().schedule_run_days) else {
            return Ok(());
        };

        loop {
            let chunk = ScheduleRunRecord::query()
                .filter(ScheduleRunRecord::created_at.lt(cutoff))
                .filter(ScheduleRunRecord::finished_at.is_not_null())
                .order_by(ScheduleRunRecord::id.asc())
                .limit(PRUNE_CHUNK)
                .get()
                .await?;
            if chunk.is_empty() {
                return Ok(());
            }
            log_files::delete_all(chunk.iter().filter_map(|run| run.log_path.clone()).collect()).await;
            ScheduleRunRecord::query()
                .filter(ScheduleRunRecord::id.is_in(chunk.iter().map(|run| run.id).collect::<Vec<_>>()))
                .delete()
                .await?;
        }
    }
}

/// Deletes log files whose row a cascade removed without running any model code.
#[derive(Queueable)]
pub struct PruneOrphanLogs;

#[job(timeout = 10.minutes())]
impl PruneOrphanLogs {
    async fn handle(self) -> laravel::Result<()> {
        crate::actions::log_cleanup::sweep_orphans().await
    }
}

/// Deletes failed jobs, finished batches and lock rows nothing will release.
#[derive(Queueable)]
pub struct PruneQueueTables;

#[job(timeout = 5.minutes())]
impl PruneQueueTables {
    async fn handle(self) -> laravel::Result<()> {
        let now: Timestamp = laravel::now().into();
        db::table("cache_locks")
            .filter(col("expiration").lt(now))
            .delete()
            .await?;

        if let Some(cutoff) = cutoff(laravel::config().section::<Retention>().failed_job_days) {
            db::table("failed_jobs")
                .filter(col("failed_at").lt(cutoff))
                .delete()
                .await?;
            db::table("job_batches")
                .filter(col("created_at").lt(cutoff))
                .filter(col("finished_at").is_not_null())
                .delete()
                .await?;
        }
        Ok(())
    }
}

/// Lets SQLite refresh its planner statistics and hand free pages back to the file.
#[derive(Queueable)]
pub struct OptimizeDatabase;

#[job(timeout = 10.minutes())]
impl OptimizeDatabase {
    async fn handle(self) -> laravel::Result<()> {
        let connection = db::default_connection()?;
        if connection.driver() != Driver::Sqlite {
            return Ok(());
        }
        connection.query("PRAGMA optimize").statement().await?;
        // A no-op unless the file uses auto_vacuum = incremental.
        connection.query("PRAGMA incremental_vacuum(1000)").statement().await?;
        Ok(())
    }
}
