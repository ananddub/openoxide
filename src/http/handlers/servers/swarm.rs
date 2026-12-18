use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use os::docker::DockerCli;
use serde_json::{Value, json};

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm::LeaveSwarmQuery;
use crate::models::{Server, ServerPolicy, User};
use crate::services::swarm;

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

pub async fn show(Authenticated(user): Authenticated<User>, mut server: Server) -> laravel::Result<Json<Value>> {
    user.authorize(ServerPolicy::view, &server).await?;

    overview(&mut server).await
}

pub async fn store(Authenticated(user): Authenticated<User>, mut server: Server) -> laravel::Result<Json<Value>> {
    user.authorize(ServerPolicy::update, &server).await?;

    let docker = docker(&server)?;
    let status = swarm::status(&docker).await.map_err(remote_failed)?;
    if status.active {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "swarm_active",
            "This server is already part of a Swarm.",
        ));
    }

    swarm::init(
        &docker,
        swarm::advertise_addr(&server.host, server.public_ip.as_deref()).as_deref(),
    )
    .await
    .map_err(remote_failed)?;
    swarm::ensure_overlay_networks(&docker).await.map_err(remote_failed)?;
    audit(&user, &server, "server.swarm_initialized").await;

    overview(&mut server).await
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mut server: Server,
    Query(query): Query<LeaveSwarmQuery>,
) -> laravel::Result<Json<Value>> {
    user.authorize(ServerPolicy::update, &server).await?;

    let docker = docker(&server)?;
    let force = query.force.unwrap_or(false);
    let status = swarm::status(&docker).await.map_err(remote_failed)?;
    if !force && swarm::is_last_manager(&status) && swarm::stack_count(&docker).await.map_err(remote_failed)? > 0 {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "last_manager",
            "This is the last manager and Swarm stacks are still running. Remove them first, or leave with force.",
        ));
    }
    let survivor = swarm::surviving_manager(&server).await;
    if let (Some((_, survivor)), Some(node_id), true) = (&survivor, status.node_id.as_deref(), status.manager) {
        swarm::demote_leaving(survivor, node_id).await;
    }
    // Docker only lets a manager leave when forced; the panel's own guard above is the safety net.
    swarm::leave(&docker, force || status.manager)
        .await
        .map_err(remote_failed)?;
    if let (Some((_, survivor)), Some(node_id)) = (&survivor, status.node_id.as_deref()) {
        swarm::forget_left_node(survivor, node_id).await;
    }
    audit(&user, &server, "server.swarm_left").await;

    overview(&mut server).await
}

/// Refreshes the cached columns and returns the server's own status with the nodes its manager lists.
async fn overview(server: &mut Server) -> laravel::Result<Json<Value>> {
    // A host the panel cannot reach is a conflict, not a failed Swarm command.
    docker(server)?;
    let status = swarm::sync(server).await.map_err(remote_failed)?;
    let mut nodes_error = None;
    let nodes = match swarm::control(server).await {
        Ok((_, docker)) if status.active => {
            let current = if status.manager { status.node_id.clone() } else { None };
            match swarm::nodes(&docker, current.as_deref()).await {
                Ok(nodes) => nodes,
                Err(error) => {
                    nodes_error = Some(error);
                    Vec::new()
                }
            }
        }
        Err(error) if status.active => {
            nodes_error = Some(error);
            Vec::new()
        }
        _ => Vec::new(),
    };

    Ok(Json(json!({
        "status": status,
        "nodes": nodes,
        "nodes_error": nodes_error,
        "control_server_id": server.swarm_manager_server_id,
    })))
}

pub(super) async fn audit(user: &User, server: &Server, action: &str) {
    AuditRecorded::emit(user, action, "infrastructure", "server", Some(&server.name), None).await;
}
