//! Docker's own one-step `service rollback` to the previous spec. It is distinct from
//! `deployment_rollbacks`, which redeploys an earlier deployment's stored image.

use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::cache;
use laravel::http::{Json, StatusCode};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions;
use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::handlers::projects::services::load_authorized_service;
use crate::models::{Deployment, DeploymentStatus, Service, ServicePolicy, User};
use crate::services::deploy::swarm::rollout::{RollbackProgress, has_previous_spec, wait_rollback};
use crate::services::deploy::swarm::stack_name;

const WAIT: Duration = Duration::from_secs(30);

pub async fn store(Authenticated(user): Authenticated<User>, service: Service) -> laravel::Result<Json<Value>> {
    let (mut service, executor) = load_authorized_service(&user, service.id, ServicePolicy::update).await?;
    if !service.on_swarm() {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "not_swarm",
            "This service runs standalone.",
        ));
    }
    let busy = || {
        ApiError::response(
            StatusCode::CONFLICT,
            "deployment_in_progress",
            "Another operation on this service is in progress.",
        )
    };
    let name = format!("{}_app", stack_name(service.id as i64));
    let progress = cache::lock(&actions::deployments::operation_lock(service.id), 2.minutes())?
        .get(async || {
            let deploying = Deployment::query()
                .filter(Deployment::service_id.eq(service.id) & Deployment::status.is_in(DeploymentStatus::ACTIVE))
                .exists()
                .await?;
            if deploying {
                return Err(busy());
            }
            let docker = executor.docker(Duration::from_secs(60));
            let remote = |error: String| ApiError::response(StatusCode::BAD_GATEWAY, "remote_failed", error);
            if !has_previous_spec(&docker, &name).await.map_err(remote)? {
                return Err(ApiError::response(
                    StatusCode::CONFLICT,
                    "no_previous_spec",
                    "Docker has no earlier version of this service to roll back to.",
                ));
            }
            docker
                .services()
                .rollback(&name)
                .detach()
                .run()
                .await
                .map_err(|error| remote(format!("docker service rollback failed: {error}")))?;
            wait_rollback(&docker, &name, WAIT).await.map_err(remote)
        })
        .await?
        .ok_or_else(busy)?;

    let state = match &progress {
        RollbackProgress::Completed => "rollback_completed",
        RollbackProgress::Paused(_) => "rollback_paused",
        RollbackProgress::Running => "rollback_started",
    };
    update!(service {
        swarm_last_update_state: Some(state.to_string()),
    })
    .await?;
    AuditRecorded::emit(
        &user,
        "service.swarm_rolled_back",
        "deployments",
        "service",
        Some(&service.name),
        None,
    )
    .await;

    Ok(Json(
        json!({ "state": state, "converged": progress == RollbackProgress::Completed }),
    ))
}
