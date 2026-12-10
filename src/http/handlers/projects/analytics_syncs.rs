use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::dto::errors::ApiError;
use crate::models::{Server, Service, ServicePolicy, User};
use crate::services::analytics::collector;

#[derive(Serialize)]
pub struct SyncResult {
    pub enabled: bool,
    /// `None` when a sync of this server was already running.
    pub requests: Option<u64>,
}

/// Reads the server's access log now instead of waiting for the scheduler.
pub async fn store(Authenticated(user): Authenticated<User>, service: Service) -> laravel::Result<Json<SyncResult>> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::view, &service).await?;

    if !service.analytics_enabled {
        return Ok(Json(SyncResult {
            enabled: false,
            requests: None,
        }));
    }

    let Some(server) = Server::find(service.server_id.unwrap_or_default()).await? else {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "host_unavailable",
            "Service has no server assigned.",
        ));
    };
    let requests = collector::sync(&server)
        .await
        .map_err(|error| ApiError::response(StatusCode::BAD_GATEWAY, "remote_failed", error))?;

    Ok(Json(SyncResult {
        enabled: true,
        requests,
    }))
}
