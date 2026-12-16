use laravel::queue::{Queueable, job};

use crate::config::analytics::Analytics;
use crate::models::{Server, ServiceTrafficBreakdown, ServiceTrafficBucket};
use crate::services::analytics::collector;

const PRUNE_CHUNK: u64 = 1000;

#[derive(Queueable)]
pub struct SyncAccessLogs {
    pub server_id: u64,
}

#[job(timeout = 90.seconds())]
impl SyncAccessLogs {
    async fn handle(self) -> laravel::Result<()> {
        let Some(server) = Server::find(self.server_id).await? else {
            return Ok(());
        };
        // The next minute's run picks up from the same position.
        if let Err(error) = collector::sync(&server).await {
            tracing::warn!(server = self.server_id, %error, "access log was not read");
        }
        Ok(())
    }
}

#[derive(Queueable)]
pub struct PruneServiceAnalytics;

#[job(timeout = 5.minutes())]
impl PruneServiceAnalytics {
    async fn handle(self) -> laravel::Result<()> {
        let days = laravel::config().section::<Analytics>().retention_days;
        if days == 0 {
            return Ok(());
        }
        let cutoff = laravel::now().timestamp().as_second() - i64::from(days) * 86_400;
        loop {
            let deleted = ServiceTrafficBucket::query()
                .filter(ServiceTrafficBucket::bucket.lt(cutoff))
                .order_by(ServiceTrafficBucket::id.asc())
                .limit(PRUNE_CHUNK)
                .delete()
                .await?;
            if deleted == 0 {
                break;
            }
        }
        loop {
            let deleted = ServiceTrafficBreakdown::query()
                .filter(ServiceTrafficBreakdown::bucket.lt(cutoff))
                .order_by(ServiceTrafficBreakdown::id.asc())
                .limit(PRUNE_CHUNK)
                .delete()
                .await?;
            if deleted == 0 {
                break;
            }
        }
        Ok(())
    }
}
