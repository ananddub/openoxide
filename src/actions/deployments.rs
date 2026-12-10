use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::{cache, db};

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::jobs::DeployService;
use crate::jobs::deploy_service::NO_SERVER;
use crate::models::{Deployment, DeploymentStatus, Service, ServiceKind, ServiceStatus, User};

/// Held while something changes a service's container: queueing a deploy, stop, restart.
pub fn operation_lock(service_id: u64) -> String {
    format!("service-operation:{service_id}")
}

/// Queues a deployment. A repeated `request_id` returns the deployment it already created;
/// otherwise a service without a server, or with a queued or running deployment, answers 409.
pub async fn start(user: &User, service: &Service, request_id: Option<&str>) -> laravel::Result<Deployment> {
    queue(user, service, request_id, None).await
}

/// Queues a deployment of what an earlier successful one ran, with the service's current settings.
pub async fn rollback(user: &User, service: &Service, source: &Deployment) -> laravel::Result<Deployment> {
    let refused = |message: &str| ApiError::response(StatusCode::CONFLICT, "rollback_unavailable", message);
    if service.kind == ServiceKind::Database {
        return Err(refused("Databases cannot be rolled back."));
    }
    if source.status != DeploymentStatus::Succeeded || !source.rollbackable {
        return Err(refused("That deployment kept nothing to roll back to."));
    }
    let current = Deployment::query()
        .filter(Deployment::service_id.eq(service.id) & Deployment::status.eq(DeploymentStatus::Succeeded))
        .order_by(Deployment::id.desc())
        .first()
        .await?;
    if current.is_some_and(|current| current.id == source.id) {
        return Err(refused("That deployment is the one currently running."));
    }

    queue(user, service, None, Some(source.id)).await
}

async fn queue(
    user: &User,
    service: &Service,
    request_id: Option<&str>,
    rollback_of: Option<u64>,
) -> laravel::Result<Deployment> {
    let service_id = service.id;

    // Acquired outside the transaction so it is released only after the commit.
    let (deployment, created) = cache::lock(&operation_lock(service_id), 30.seconds())?
        .block(5.seconds())
        .get(async || {
            db::transaction_with_attempts(3, async |_| {
                // Writing first serializes concurrent requests on both SQLite and Postgres...
                update!(Service::query().filter(Service::id.eq(service_id)) {
                    updated_at: laravel::now(),
                })
                .await?;

                if let Some(request_id) = request_id {
                    let replayed = Deployment::query()
                        .filter(Deployment::service_id.eq(service_id) & Deployment::request_id.eq(request_id))
                        .first()
                        .await?;
                    if let Some(deployment) = replayed {
                        return Ok((deployment, false));
                    }
                }

                if service.server_id.is_none() {
                    return Err(ApiError::response(StatusCode::CONFLICT, "no_server", NO_SERVER));
                }

                let busy = Deployment::query()
                    .filter(Deployment::service_id.eq(service_id) & Deployment::status.is_in(DeploymentStatus::ACTIVE))
                    .exists()
                    .await?;
                if busy {
                    return Err(ApiError::response(
                        StatusCode::CONFLICT,
                        "deployment_in_progress",
                        "Deployment already in progress.",
                    ));
                }

                let deployment = create!(Deployment {
                    service_id: service_id,
                    status: DeploymentStatus::Queued,
                    request_id: request_id,
                    rollback_of_id: rollback_of,
                })
                .await?;
                DeployService {
                    deployment_id: deployment.id,
                }
                .dispatch()
                .await?;

                Ok((deployment, true))
            })
            .await
        })
        .await?;

    if created {
        let (action, detail) = match rollback_of {
            Some(source) => (
                "deployment.rolled_back",
                format!("Deployment #{} rolls back to #{source}", deployment.id),
            ),
            None => ("deployment.triggered", format!("Deployment #{}", deployment.id)),
        };
        AuditRecorded::emit(
            user,
            action,
            "deployments",
            "service",
            Some(&service.name),
            Some(&detail),
        )
        .await;
    }

    Ok(deployment)
}

/// Locks a deployment for the current transaction if it is still in one of `from`, so a
/// cancellation and the worker cannot overwrite each other.
pub async fn lock_in(id: u64, from: &[DeploymentStatus]) -> laravel::Result<Option<Deployment>> {
    let locked = update!(Deployment::query().filter(Deployment::id.eq(id) & Deployment::status.is_in(from.to_vec())) {
        updated_at: laravel::now(),
    })
    .await?;
    if locked == 0 {
        return Ok(None);
    }

    Deployment::find(id).await
}

/// Cancels a queued or running deployment; the worker notices and stops. Answers 409 once finished.
pub async fn cancel(user: &User, service: &Service, deployment_id: u64) -> laravel::Result<Deployment> {
    let service_id = service.id;

    let deployment = db::transaction_with_attempts(3, async |_| {
        let Some(mut deployment) = lock_in(deployment_id, &DeploymentStatus::ACTIVE).await? else {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "deployment_finished",
                "Deployment has already finished.",
            ));
        };
        update!(deployment {
            status: DeploymentStatus::Cancelled,
            finished_at: Some(laravel::now()),
        })
        .await?;

        let mut service = Service::query().find_or_fail(service_id).await?;
        if service.status == ServiceStatus::Building {
            let status = match service.last_deployed_at {
                Some(_) => ServiceStatus::Running,
                None => ServiceStatus::Idle,
            };
            update!(service { status: status }).await?;
        }

        Ok(deployment)
    })
    .await?;

    AuditRecorded::emit(
        user,
        "deployment.cancelled",
        "deployments",
        "service",
        Some(&service.name),
        Some(&format!("Deployment #{}", deployment.id)),
    )
    .await;

    Ok(deployment)
}
