//! Changing a Swarm service's replica count in place with `docker service scale`, without redeploying.

use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::cache;
use laravel::http::{Json, StatusCode};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions;
use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm_settings::ScaleService;
use crate::http::handlers::projects::services::load_authorized_service;
use crate::models::{Deployment, DeploymentStatus, Service, ServiceKind, ServicePolicy, User};
use crate::services::deploy::swarm::SwarmSettings;
use crate::services::deploy::swarm::rollout::wait_replicas;
use crate::services::deploy::swarm::settings::MAX_REPLICAS;
use crate::services::deploy::swarm::stack_name;

/// How long the request waits for the new tasks before answering that they are still converging.
const WAIT: Duration = Duration::from_secs(20);

pub async fn store(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<ScaleService>,
) -> laravel::Result<Json<Value>> {
    let mut service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;
    if !service.on_swarm() {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "not_swarm",
            "Only Swarm services are scaled this way.",
        ));
    }
    if form.replicas > MAX_REPLICAS {
        invalid!(replicas => format!("Use at most {MAX_REPLICAS} replicas."));
    }
    if service.kind == ServiceKind::Database && form.replicas > 1 {
        invalid!(replicas => "A database runs a single replica.");
    }
    let mut settings = service
        .swarm()
        .map_err(|error| ApiError::response(StatusCode::CONFLICT, "invalid_swarm_settings", error))?;
    if settings.mode_kind() != crate::services::deploy::swarm::settings::ModeKind::Replicated {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "not_replicated",
            "Global and job services are not scaled; they run one task per node or per completion.",
        ));
    }

    // Everything the request can be refused for is checked before the host is reached.
    let (_, executor) = load_authorized_service(&user, service.id, ServicePolicy::update).await?;
    let busy = || {
        ApiError::response(
            StatusCode::CONFLICT,
            "deployment_in_progress",
            "Another operation on this service is in progress.",
        )
    };
    let replicas = form.replicas;
    let name = format!("{}_app", stack_name(service.id as i64));
    let converged = cache::lock(&actions::deployments::operation_lock(service.id), 2.minutes())?
        .get(async || {
            let deploying = Deployment::query()
                .filter(Deployment::service_id.eq(service.id) & Deployment::status.is_in(DeploymentStatus::ACTIVE))
                .exists()
                .await?;
            if deploying {
                return Err(busy());
            }
            let docker = executor.docker(Duration::from_secs(60));
            docker
                .services()
                .scale()
                .service(&name, replicas as u32)
                .detach()
                .run()
                .await
                .map_err(|error| {
                    ApiError::response(
                        StatusCode::BAD_GATEWAY,
                        "remote_failed",
                        format!("docker service scale failed: {error}"),
                    )
                })?;
            Ok(wait_replicas(&docker, &name, replicas, WAIT).await.unwrap_or(false))
        })
        .await?
        .ok_or_else(busy)?;

    keep_replicas(&mut settings, replicas);
    update!(service {
        replicas: replicas as i32,
        swarm_settings: Some(settings.to_json()),
    })
    .await?;
    AuditRecorded::emit(
        &user,
        "service.scaled",
        "deployments",
        "service",
        Some(&service.name),
        None,
    )
    .await;

    Ok(Json(json!({ "replicas": replicas, "converged": converged })))
}

/// An explicit `Replicated.Replicas` would override the service's count at the next deploy.
fn keep_replicas(settings: &mut SwarmSettings, replicas: u64) {
    if let Some(replicated) = settings.mode.as_mut().and_then(|mode| mode.replicated.as_mut())
        && replicated.replicas.is_some()
    {
        replicated.replicas = Some(replicas);
    }
}
