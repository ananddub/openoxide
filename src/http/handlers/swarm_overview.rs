use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::dto::infra::SwarmPageQuery;
use crate::models::{Server, ServerStatus, User};

/// One Swarm cluster and the server that answers for it.
#[derive(Serialize)]
struct SwarmCluster {
    cluster_id: Option<String>,
    server_id: u64,
    server_ids: Vec<u64>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<SwarmPageQuery>,
) -> laravel::Result<Page> {
    let servers = Server::query()
        .filter(Server::user_id.eq(user.id))
        .order_by(Server::id.asc())
        .get()
        .await?;

    let all = query.server.as_deref() == Some("all") && !servers.is_empty();
    let requested = query.server.as_deref().and_then(|id| id.parse::<u64>().ok());

    // Prefer the requested server, then a Swarm manager, then whichever server comes first.
    let selected = requested
        .and_then(|id| servers.iter().find(|server| server.id == id))
        .or_else(|| servers.iter().find(|server| server.swarm_manager()))
        .or_else(|| servers.first());
    let selected_id = if all { None } else { selected.map(|server| server.id) };
    let clusters = if all { swarm_clusters(&servers) } else { Vec::new() };

    Ok(inertia::render(
        "Swarm",
        props! {
            servers => servers,
            selectedServerId => selected_id,
            allServers => all,
            clusters => clusters,
        },
    ))
}

/// Groups Swarm members by cluster so each cluster is read once, through an online manager when there is one.
fn swarm_clusters(servers: &[Server]) -> Vec<SwarmCluster> {
    let mut groups: Vec<(String, Vec<&Server>)> = Vec::new();
    for server in servers.iter().filter(|server| server.swarm_role.is_some()) {
        let key = server
            .swarm_cluster_id
            .clone()
            .or_else(|| server.swarm_manager_server_id.map(|id| format!("manager-{id}")))
            .unwrap_or_else(|| format!("server-{}", server.id));
        match groups.iter_mut().find(|(existing, _)| *existing == key) {
            Some((_, members)) => members.push(server),
            None => groups.push((key, vec![server])),
        }
    }

    groups
        .into_iter()
        .filter_map(|(_, members)| {
            let target = members
                .iter()
                .find(|server| server.swarm_manager() && server.status == ServerStatus::Online)
                .or_else(|| members.iter().find(|server| server.swarm_manager()))
                .or_else(|| members.first())?;
            Some(SwarmCluster {
                cluster_id: target.swarm_cluster_id.clone(),
                server_id: target.id,
                server_ids: members.iter().map(|server| server.id).collect(),
            })
        })
        .collect()
}
