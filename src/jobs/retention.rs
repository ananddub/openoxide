use laravel::queue::{Queueable, job};
use laravel::time::{Timestamp, ToSpan};

use crate::config::retention::Retention;
use crate::models::{AuditLog, Deployment, DeploymentStatus, Service};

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
                let deleted = Deployment::query()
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
                    .delete()
                    .await?;
                if deleted == 0 {
                    break;
                }
            }
        }
        Ok(())
    }
}
