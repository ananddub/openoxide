use laravel::queue::{Queueable, job};

use crate::services::swarm_snapshots;

/// Reads the Swarm of one server, stores the snapshot and pushes it to the owner's sessions. Queued
/// through `swarm_snapshots::request`, which keeps it to one per server and skips fresh snapshots.
#[derive(Queueable)]
pub struct SyncSwarm {
    pub server_id: u64,
}

#[job(timeout = 60.seconds())]
impl SyncSwarm {
    pub async fn handle(self) -> laravel::Result<()> {
        let outcome = swarm_snapshots::capture(&[self.server_id]).await;
        swarm_snapshots::release(self.server_id).await?;

        outcome
    }

    async fn failed(self, _error: &laravel::Error) -> laravel::Result<()> {
        swarm_snapshots::release(self.server_id).await
    }
}
