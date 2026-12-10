use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::cache;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;

use crate::http::dto::errors::ApiError;
use crate::http::dto::servers::LiveContainersResponse;
use crate::models::{Server, ServerPolicy, User};
use crate::services::containers::{self, LiveContainer};
use crate::services::server_executor::ServerExecutor;

const SAMPLE_TTL: Duration = Duration::from_secs(4);

/// The polling fallback for pages that are not receiving `containers.sampled` broadcasts.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    server: Server,
) -> laravel::Result<Json<LiveContainersResponse>> {
    user.authorize(ServerPolicy::view, &server).await?;

    let executor = ServerExecutor::new(&server)
        .map_err(|error| ApiError::response(StatusCode::CONFLICT, "host_unavailable", error))?;
    // Shared by every polling tab: a sample over the mailbox writes `agent_commands` rows. Failures
    // are cached too, so an unreachable host is not retried by each of them.
    let sampled: Result<Vec<LiveContainer>, String> =
        cache::remember(&format!("servers.{}.containers", server.id), SAMPLE_TTL, async || {
            Ok(containers::sample(&executor).await)
        })
        .await?;
    let containers = sampled.map_err(|error| ApiError::response(StatusCode::BAD_GATEWAY, "remote_failed", error))?;

    Ok(Json(LiveContainersResponse { containers }))
}
