use axum::extract::Path;
use laravel::auth::Authenticated;
use laravel::http::StatusCode;
use laravel::prelude::*;
use os::docker::core::types::{NodeAvailability, NodeRole};

use super::swarm::{Accepted, accept, docker};
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm::UpdateSwarmNode;
use crate::jobs::SwarmOperation;
use crate::models::{Server, ServerPolicy, User};
use crate::services::swarm::{self, NodeChange};

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Path((server_id, node_id)): Path<(u64, String)>,
    Valid(input): Valid<UpdateSwarmNode>,
) -> laravel::Result<Accepted> {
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

    docker(&server)?;

    accept(
        &user,
        &server,
        SwarmOperation::UpdateNode {
            server_id: server.id,
            node_id,
            change,
        },
    )
    .await
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Path((server_id, node_id)): Path<(u64, String)>,
) -> laravel::Result<Accepted> {
    let server = Server::query().find_or_fail(server_id).await?;
    user.authorize(ServerPolicy::update, &server).await?;
    let node_id = node_id_or_invalid(node_id)?;

    docker(&server)?;

    accept(
        &user,
        &server,
        SwarmOperation::RemoveNode {
            server_id: server.id,
            node_id,
        },
    )
    .await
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
