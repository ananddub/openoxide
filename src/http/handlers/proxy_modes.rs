use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::infra::StoreProxyMode;
use crate::models::{ProxyMode, ProxyStatus, Server, ServerPolicy, User};
use crate::services::proxy;

/// Moves the server's Traefik between a plain container and a Swarm service. The previous runtime
/// is put back when the new one does not come up, so a failed switch leaves a working proxy.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut server: Server,
    Valid(input): Valid<StoreProxyMode>,
) -> laravel::Result<Json<Value>> {
    user.authorize(ServerPolicy::update, &server).await?;

    let target = match input.mode.as_str() {
        "container" => ProxyMode::Container,
        "swarm_service" => ProxyMode::SwarmService,
        _ => {
            return Err(failed(
                StatusCode::UNPROCESSABLE_ENTITY,
                "Mode must be container or swarm_service.",
            ));
        }
    };
    if server.proxy_runtime() == target {
        return Err(failed(StatusCode::CONFLICT, "The proxy already runs in that mode."));
    }
    if target == ProxyMode::SwarmService && !server.swarm_manager() {
        return Err(failed(
            StatusCode::CONFLICT,
            "Traefik can run as a Swarm service only on a Swarm manager. Initialize Swarm on this server first.",
        ));
    }

    let (acme_email, https, redirect) = (
        server.proxy_acme_email.clone(),
        server.proxy_https_enabled,
        server.proxy_http_redirect,
    );
    let custom = server.proxy_config_yml.clone();
    let switched = match target {
        ProxyMode::SwarmService => {
            proxy::apply_swarm_service(&server, acme_email.as_deref(), https, redirect, custom.as_deref()).await
        }
        ProxyMode::Container => {
            proxy::apply_container_from_swarm(&server, acme_email.as_deref(), https, redirect, custom.as_deref()).await
        }
    };
    let message = switched.map_err(|error| failed(StatusCode::UNPROCESSABLE_ENTITY, error))?;

    let mode = match target {
        ProxyMode::Container => "container",
        ProxyMode::SwarmService => "swarm_service",
    };
    update!(server {
        proxy_mode: mode,
        proxy_status: ProxyStatus::Running,
        proxy_last_checked_at: Some(laravel::now()),
    })
    .await?;
    AuditRecorded::emit(
        &user,
        "infra.proxy_mode_changed",
        "infrastructure",
        "server",
        Some(&server.name),
        None,
    )
    .await;

    Ok(Json(json!({ "mode": mode, "message": message })))
}

// 422 because the failure mixes bad input with host errors, and `useHttp` only surfaces messages for 422.
fn failed(status: StatusCode, message: impl Into<String>) -> laravel::Error {
    ApiError::response(status, "proxy_mode_failed", message.into())
}
