use laravel::queue::{Queueable, job};

use crate::models::Server;
use crate::services::swarm;

/// Refreshes the cached Swarm state of one server, and for a manager links its nodes to panel servers.
#[derive(Queueable)]
pub struct SyncSwarm {
    pub server_id: u64,
}

#[job(timeout = 60.seconds())]
impl SyncSwarm {
    pub async fn handle(self) -> laravel::Result<()> {
        let Some(mut server) = Server::find(self.server_id).await? else {
            return Ok(());
        };
        // The next minute's run tries again; an unreachable host only records the error state.
        match swarm::sync(&mut server).await {
            Ok(status) if status.manager => {
                if let Ok(docker) = swarm::docker(&server)
                    && let Ok(nodes) = swarm::nodes(&docker, status.node_id.as_deref()).await
                    && let Err(error) = swarm::link_members(&server, &nodes).await
                {
                    tracing::warn!(server = server.id, %error, "swarm nodes were not linked to servers");
                }
            }
            Ok(_) => {}
            Err(error) => tracing::debug!(server = server.id, %error, "swarm state was not read"),
        }
        Ok(())
    }
}
