use laravel::auth::Authenticated;
use laravel::http::StatusCode;
use laravel::prelude::*;
use os::docker::core::types::SwarmRole;

use super::swarm::{Accepted, accept, docker};
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm::StoreSwarmJoin;
use crate::jobs::SwarmOperation;
use crate::models::{Server, ServerPolicy, User, Workspace};

/// Joins this panel server to the Swarm another of the user's servers manages.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Valid(input): Valid<StoreSwarmJoin>,
) -> laravel::Result<Accepted> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    user.authorize(ServerPolicy::update, &server).await?;

    let role = input
        .role
        .as_deref()
        .unwrap_or("worker")
        .parse::<SwarmRole>()
        .map_err(invalid)?;
    if input.manager_server_id == server.id {
        return Err(invalid("A server cannot join its own Swarm.".to_string()));
    }
    let manager = Server::query()
        .filter(Server::id.eq(input.manager_server_id) & crate::in_workspace!(Server, scope))
        .first()
        .await?
        .ok_or_else(|| invalid("Selected manager server was not found.".to_string()))?;
    user.authorize(ServerPolicy::update, &manager).await?;

    docker(&server)?;

    let moving = server.swarm_role.is_some() || server.swarm_cluster_id.is_some();
    accept(
        &user,
        &server,
        SwarmOperation::Join {
            server_id: server.id,
            manager_server_id: manager.id,
            role,
            moving,
        },
    )
    .await
}

fn invalid(message: String) -> laravel::Error {
    ApiError::response(StatusCode::UNPROCESSABLE_ENTITY, "invalid_input", message)
}
