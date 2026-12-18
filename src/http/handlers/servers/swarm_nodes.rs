use axum::extract::Path;
use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use os::docker::core::types::{NodeAvailability, NodeRole};
use serde_json::{Value, json};

use super::swarm::{audit, control, remote_failed};
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm::UpdateSwarmNode;
use crate::models::{Server, ServerPolicy, User};
use crate::services::swarm::{self, NodeChange, NodeChangeError, RemoveNodeError};

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Path((server_id, node_id)): Path<(u64, String)>,
    Valid(input): Valid<UpdateSwarmNode>,
) -> laravel::Result<Json<Value>> {
    let server = Server::query().find_or_fail(server_id).await?;
    user.authorize(ServerPolicy::update, &server).await?;
    let node_id = node_id_or_invalid(node_id)?;

    let change = NodeChange {
        role: input
            .role
            .as_deref()
            .map(str::parse::<NodeRole>)
            .transpose()
            .map_err(invalid)?,
        availability: input
            .availability
            .as_deref()
            .map(str::parse::<NodeAvailability>)
            .transpose()
            .map_err(invalid)?,
        add_labels: input.add_labels.unwrap_or_default().into_iter().collect(),
        remove_labels: input.remove_labels.unwrap_or_default(),
    };
    if change.role.is_none()
        && change.availability.is_none()
        && change.add_labels.is_empty()
        && change.remove_labels.is_empty()
    {
        return Err(invalid("Choose a role, an availability or a label.".to_string()));
    }
    if let Some((key, value)) = change
        .add_labels
        .iter()
        .find(|(key, value)| !swarm::valid_label(key, value))
    {
        return Err(invalid(format!("`{key}={value}` is not a valid node label.")));
    }
    if let Some(key) = change.remove_labels.iter().find(|key| !swarm::valid_label(key, "")) {
        return Err(invalid(format!("`{key}` is not a valid node label.")));
    }

    let (manager, docker) = control(&server).await?;
    if change.role == Some(NodeRole::Worker) {
        let status = swarm::status(&docker).await.map_err(remote_failed)?;
        let nodes = swarm::nodes(&docker, status.node_id.as_deref())
            .await
            .map_err(remote_failed)?;
        let target_is_manager = nodes
            .iter()
            .any(|node| node.id == node_id && node.role == NodeRole::Manager);
        if target_is_manager && let Some(block) = swarm::check_demote(&docker, &node_id).await.map_err(remote_failed)? {
            return Err(ApiError::response(StatusCode::CONFLICT, block.code(), block.message()));
        }
        if target_is_manager && swarm::is_last_manager(&status) {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "last_manager",
                "This is the cluster's last manager; promote another node before demoting it.",
            ));
        }
    }
    swarm::change_node(&manager, &docker, &node_id, change)
        .await
        .map_err(|error| match error {
            NodeChangeError::Offline(message) => ApiError::response(StatusCode::CONFLICT, "node_offline", message),
            NodeChangeError::Stateful(message) => {
                ApiError::response(StatusCode::CONFLICT, "stateful_services", message)
            }
            NodeChangeError::Remote(message) => remote_failed(message),
        })?;
    audit(&user, &server, "server.swarm_node_updated").await;

    Ok(Json(json!({ "node": node_id })))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Path((server_id, node_id)): Path<(u64, String)>,
) -> laravel::Result<Json<Value>> {
    let server = Server::query().find_or_fail(server_id).await?;
    user.authorize(ServerPolicy::update, &server).await?;
    let node_id = node_id_or_invalid(node_id)?;

    let (manager, docker) = control(&server).await?;
    swarm::remove_node_cleanly(&manager, &docker, &node_id)
        .await
        .map_err(|error| match error {
            RemoveNodeError::LastManager => ApiError::response(
                StatusCode::CONFLICT,
                "last_manager",
                "This is the cluster's last manager; promote another node (or remove the workers) before removing it.",
            ),
            RemoveNodeError::CurrentNode => ApiError::response(
                StatusCode::CONFLICT,
                "current_node",
                "This is the manager the panel is connected to; use Leave Swarm instead.",
            ),
            RemoveNodeError::Remote(message) => remote_failed(message),
        })?;
    audit(&user, &server, "server.swarm_node_removed").await;

    Ok(Json(json!({ "node": node_id })))
}

fn invalid(message: String) -> laravel::Error {
    ApiError::response(StatusCode::UNPROCESSABLE_ENTITY, "invalid_input", message)
}

/// Node ids are lowercase alphanumerics; anything else could be read as a `docker` flag.
fn node_id_or_invalid(id: String) -> laravel::Result<String> {
    if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) {
        Ok(id)
    } else {
        Err(invalid("Invalid node id.".to_string()))
    }
}
