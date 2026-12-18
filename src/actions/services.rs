use laravel::cache;
use laravel::prelude::*;

use crate::actions::deployments::operation_lock;
use crate::actions::log_cleanup;
use crate::jobs::SyncRoutes;
use crate::models::{Deployment, DeploymentStatus, Server, Service, ServiceDomain, ServiceStatus};
use crate::services::deploy::archive::forget;
use crate::services::deploy::remove_from_host;
use crate::services::server_executor::ServerExecutor;

/// Takes the service off its host, then deletes it. The record stays whenever the host could not be
/// cleared, so nothing keeps running unlisted. `Err` is the reason to show; `Ok` holds warnings.
pub async fn delete(service: Service, remove_volumes: bool) -> laravel::Result<Result<Vec<String>, String>> {
    let busy = "A deployment or another operation is in progress. Cancel it or wait, then delete again.";

    let outcome = cache::lock(&operation_lock(service.id), 10.minutes())?
        .get(async || {
            let deployments = Deployment::query().filter(Deployment::service_id.eq(service.id));
            if deployments
                .filter(Deployment::status.is_in(DeploymentStatus::ACTIVE))
                .exists()
                .await?
            {
                return Ok(Err(busy.to_string()));
            }

            // A service that was never deployed has nothing on the host to reach for.
            let deployed = service.status != ServiceStatus::Idle
                || service.last_deployed_at.is_some()
                || Deployment::query()
                    .filter(Deployment::service_id.eq(service.id))
                    .exists()
                    .await?;
            let server = match service.server_id {
                Some(id) => Server::find(id).await?,
                None => None,
            };
            let mut warnings = Vec::new();
            if let Some(server) = server.as_ref().filter(|_| deployed) {
                let removed = async {
                    // A Swarm stack is removed from a manager, not from the worker the service names.
                    let control = match service.on_swarm() {
                        true => server.control_server().await?,
                        false => server.clone(),
                    };
                    let executor = ServerExecutor::new(&control)?;
                    remove_from_host(&service, &executor, remove_volumes).await
                }
                .await;
                match removed {
                    Ok(found) => warnings = found,
                    Err(error) => return Ok(Err(error)),
                }
            }

            let routed = ServiceDomain::query()
                .filter(ServiceDomain::service_id.eq(service.id))
                .exists()
                .await?;
            let route = server.filter(|_| routed).map(|server| SyncRoutes {
                service_id: service.id,
                server_id: server.id,
            });
            let logs = log_cleanup::service(service.id).await?;
            service.clone().delete().await?;
            log_cleanup::remove(logs).await;
            if let Some(archive) = &service.drop_archive_path {
                forget(archive).await;
            }
            if let Some(job) = route {
                job.dispatch().await?;
            }

            Ok(Ok(warnings))
        })
        .await?;

    Ok(outcome.unwrap_or_else(|| Err(busy.to_string())))
}
