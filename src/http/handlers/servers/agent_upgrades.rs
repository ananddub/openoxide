use laravel::auth::Authenticated;
use laravel::http::StatusCode;
use laravel::prelude::*;

use crate::actions::server_leases;
use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::handlers::servers;
use crate::jobs::UpdateAgent;
use crate::models::{Server, ServerPolicy, User};

pub async fn store(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<Redirect> {
    user.authorize(ServerPolicy::update, &server).await?;

    if server_leases::is_held(&server) {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "server_busy",
            "Another operation is running on this server.",
        ));
    }

    UpdateAgent { server_id: server.id }.dispatch().await?;

    AuditRecorded::emit(
        &user,
        "server.agent_update",
        "infrastructure",
        "server",
        Some(&server.name),
        None,
    )
    .await;

    Ok(redirect!(servers::index).with("status", "Agent update queued."))
}
