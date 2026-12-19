use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::dto::infra::SwarmPageQuery;
use crate::models::{Server, User, Workspace};
use crate::services::{swarm, swarm_snapshots};

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<SwarmPageQuery>,
) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let servers = Server::query()
        .filter(crate::in_workspace!(Server, scope))
        .order_by(Server::id.asc())
        .get()
        .await?;

    let requested = query.server.as_deref().and_then(|id| id.parse::<u64>().ok());
    // "All servers" is the default; only an explicit, known server id narrows the page.
    let selected = requested.and_then(|id| servers.iter().find(|server| server.id == id));
    let all = selected.is_none() && !servers.is_empty();
    let selected_id = selected.map(|server| server.id);
    let clusters = if all { swarm::clusters(&servers) } else { Vec::new() };

    // The page paints the stored snapshots at once; a stale or missing one is synced once in the
    // background and arrives over the socket.
    let scope: Vec<u64> = if all {
        clusters.iter().map(|cluster| cluster.server_id).collect()
    } else {
        selected_id.into_iter().collect()
    };
    for server_id in &scope {
        swarm_snapshots::request(*server_id, false).await?;
    }
    let initial_snapshots = swarm_snapshots::cached(&scope).await?;

    Ok(inertia::render(
        "Swarm",
        props! {
            servers => servers,
            selectedServerId => selected_id,
            allServers => all,
            clusters => clusters,
            initialSnapshots => initial_snapshots,
        },
    ))
}
