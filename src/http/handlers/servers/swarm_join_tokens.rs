use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;

use super::swarm::{control, remote_failed};
use crate::http::dto::errors::ApiError;
use crate::models::{Server, ServerPolicy, User};
use crate::services::swarm::{self, JoinCommands};

/// Join tokens grant cluster membership, so reading them takes the same permission as changing the server.
pub async fn show(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<Json<JoinCommands>> {
    user.authorize(ServerPolicy::update, &server).await?;

    let (manager, docker) = control(&server).await?;
    let commands = swarm::join_commands(&docker, &manager).await.map_err(|error| {
        if error.contains("manager") {
            ApiError::response(StatusCode::CONFLICT, "not_a_manager", error)
        } else {
            remote_failed(error)
        }
    })?;

    Ok(Json(commands))
}
