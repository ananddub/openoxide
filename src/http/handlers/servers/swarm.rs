use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use os::docker::DockerCli;
use serde_json::{Value, json};

use crate::events::SwarmPhase;
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm::LeaveSwarmQuery;
use crate::jobs::{RunSwarmOperation, SwarmOperation};
use crate::models::{Server, ServerPolicy, User};
use crate::services::{swarm, swarm_snapshots};

pub(super) fn docker(server: &Server) -> laravel::Result<DockerCli> {
    swarm::docker(server).map_err(|error| ApiError::response(StatusCode::CONFLICT, "host_unavailable", error))
}

/// The client of the server that runs cluster commands for `server`: itself, or the manager it joined.
pub(super) async fn control(server: &Server) -> laravel::Result<(Server, DockerCli)> {
    swarm::control(server)
        .await
        .map_err(|error| ApiError::response(StatusCode::CONFLICT, "host_unavailable", error))
}

pub(super) fn remote_failed(error: String) -> laravel::Error {
    ApiError::response(StatusCode::BAD_GATEWAY, "remote_failed", error)
}

/// The stored snapshot, at once; a stale or missing one is synced once in the background and pushed.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    server: Server,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::view, &server).await?;

    let request = swarm_snapshots::request(server.id, false).await?;
    let snapshot = swarm_snapshots::cached(&[server.id]).await?.into_iter().next();
    let status = if snapshot.is_none() {
        StatusCode::ACCEPTED
    } else {
        StatusCode::OK
    };

    Ok((
        status,
        Json(json!({ "snapshot": snapshot, "syncing": request.pending() })),
    ))
}

/// Initializes a Swarm on the server; the progress arrives as `swarm.operation` broadcasts.
pub async fn store(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<Accepted> {
    user.authorize(ServerPolicy::update, &server).await?;
    docker(&server)?;

    accept(&user, &server, SwarmOperation::Init { server_id: server.id }).await
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Query(query): Query<LeaveSwarmQuery>,
) -> laravel::Result<Accepted> {
    user.authorize(ServerPolicy::update, &server).await?;
    docker(&server)?;

    accept(
        &user,
        &server,
        SwarmOperation::Leave {
            server_id: server.id,
            force: query.force.unwrap_or(false),
        },
    )
    .await
}

pub(super) type Accepted = (StatusCode, Json<Value>);

/// Queues the operation and answers at once; the outcome is broadcast, not returned.
pub(super) async fn accept(user: &User, server: &Server, operation: SwarmOperation) -> laravel::Result<Accepted> {
    let action = operation.action();
    let operation_id = RunSwarmOperation::enqueue(user.id, server.swarm_cluster_id.clone(), operation).await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({
            "operation_id": operation_id,
            "action": action,
            "phase": SwarmPhase::Queued,
            "server_id": server.id,
        })),
    ))
}
