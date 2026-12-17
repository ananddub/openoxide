use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::model::update;
use laravel::prelude::*;
use os::docker::core::types::SwarmRole;
use serde_json::{Value, json};

use super::swarm::{audit, docker, remote_failed};
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm::StoreSwarmJoin;
use crate::models::{Server, ServerPolicy, User};
use crate::services::swarm::{self, JoinError};

/// Joins this panel server to the Swarm another of the user's servers manages.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut server: Server,
    Valid(input): Valid<StoreSwarmJoin>,
) -> laravel::Result<Json<Value>> {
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
        .filter(Server::id.eq(input.manager_server_id) & Server::user_id.eq(user.id))
        .first()
        .await?
        .ok_or_else(|| invalid("Selected manager server was not found.".to_string()))?;
    user.authorize(ServerPolicy::update, &manager).await?;

    let status = swarm::status(&docker(&server)?).await.map_err(remote_failed)?;
    if status.active {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "swarm_active",
            "This server is already part of a Swarm. Leave it before joining another.",
        ));
    }

    let warnings = swarm::join(&server, &manager, role)
        .await
        .map_err(|error| match error {
            JoinError::Rejected(message) => invalid(message),
            JoinError::Remote(message) => remote_failed(message),
        })?;

    let cluster_id = match swarm::status(&docker(&manager)?).await {
        Ok(status) => status.cluster_id,
        Err(_) => manager.swarm_cluster_id.clone(),
    };
    update!(server {
        swarm_manager_server_id: Some(manager.id),
        swarm_cluster_id: cluster_id.as_deref(),
    })
    .await?;
    swarm::sync(&mut server).await.map_err(remote_failed)?;
    audit(&user, &server, "server.swarm_joined").await;

    Ok(Json(
        json!({ "status": "joined", "role": role.to_string(), "warnings": warnings }),
    ))
}

fn invalid(message: String) -> laravel::Error {
    ApiError::response(StatusCode::UNPROCESSABLE_ENTITY, "invalid_input", message)
}
