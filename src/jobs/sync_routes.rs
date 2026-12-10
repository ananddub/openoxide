use laravel::queue::{Queueable, job};

use crate::models::{Server, Service};
use crate::services::server_executor::ServerExecutor;
use crate::services::{proxy, routing};

/// Rewrites a service's proxy config after its domains change, or removes it with the service.
#[derive(Queueable)]
pub struct SyncRoutes {
    pub service_id: u64,
    pub server_id: u64,
}

#[job(timeout = 5.minutes())]
impl SyncRoutes {
    pub async fn handle(self) -> laravel::Result<()> {
        let Some(server) = Server::find(self.server_id).await? else {
            return Ok(());
        };
        // An unreachable server is not worth failing the request over: the next deploy syncs again.
        let result = async {
            let executor = ServerExecutor::new(&server)?;
            match Service::find(self.service_id)
                .await
                .map_err(|error| error.to_string())?
            {
                Some(service) => routing::sync(&service, &executor).await,
                None => {
                    let file = routing::config_file(self.service_id);
                    proxy::remove_dynamic(&executor, &file).await.map(|()| Vec::new())
                }
            }
        }
        .await;
        match result {
            Ok(notes) => notes
                .iter()
                .for_each(|note| tracing::info!(service = self.service_id, "{note}")),
            Err(error) => tracing::warn!(service = self.service_id, %error, "domain routing was not updated"),
        }

        Ok(())
    }
}
