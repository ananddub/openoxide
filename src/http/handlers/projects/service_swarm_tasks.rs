//! The tasks of a Swarm service and the nodes they run on.

use std::collections::HashMap;
use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};

use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm_settings::SwarmTaskView;
use crate::http::handlers::projects::services::load_authorized_service;
use crate::models::{Server, Service, ServicePolicy, User, Workspace};
use crate::services::deploy::swarm::rollout::tasks;
use crate::services::deploy::swarm::stack_name;
use crate::services::swarm;

const TIMEOUT: Duration = Duration::from_secs(30);

/// Panel servers by node hostname, for the nodes of the cluster the tasks run in.
async fn servers_by_hostname(user: &User, docker: &os::docker::DockerCli) -> HashMap<String, u64> {
    let Ok(workspace) = Workspace::active(user).await else {
        return HashMap::new();
    };
    let scope = workspace.scope();
    let Ok(nodes) = swarm::nodes(docker, None).await else {
        return HashMap::new();
    };
    let ids: Vec<String> = nodes.iter().map(|node| node.id.clone()).collect();
    let Ok(servers) = Server::query()
        .filter(crate::in_workspace!(Server, scope) & Server::swarm_node_id.is_in(&ids))
        .get()
        .await
    else {
        return HashMap::new();
    };
    nodes
        .into_iter()
        .filter_map(|node| {
            servers
                .iter()
                .find(|server| server.swarm_node_id.as_deref() == Some(node.id.as_str()))
                .map(|server| (node.hostname, server.id))
        })
        .collect()
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    service: Service,
) -> laravel::Result<Json<Vec<SwarmTaskView>>> {
    let (service, executor) = load_authorized_service(&user, service.id, ServicePolicy::view).await?;
    if !service.on_swarm() {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "not_swarm",
            "This service runs standalone.",
        ));
    }
    let docker = executor.docker(TIMEOUT);
    let service_name = format!("{}_app", stack_name(service.id as i64));
    let tasks = tasks(&docker, &service_name)
        .await
        .map_err(|error| ApiError::response(StatusCode::BAD_GATEWAY, "remote_failed", error))?;
    let servers = servers_by_hostname(&user, &docker).await;

    Ok(Json(
        tasks
            .into_iter()
            .map(|task| SwarmTaskView {
                server_id: servers.get(&task.node).copied(),
                task,
            })
            .collect(),
    ))
}
