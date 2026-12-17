use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::dto::infra::SwarmPageQuery;
use crate::models::{Server, User};

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<SwarmPageQuery>,
) -> laravel::Result<Page> {
    let servers = Server::query()
        .filter(Server::user_id.eq(user.id))
        .order_by(Server::id.asc())
        .get()
        .await?;

    // Prefer the requested server, then a Swarm manager, then whichever server comes first.
    let selected = query
        .server
        .and_then(|id| servers.iter().find(|server| server.id == id))
        .or_else(|| servers.iter().find(|server| server.swarm_manager()))
        .or_else(|| servers.first());
    let selected_id = selected.map(|server| server.id);

    Ok(inertia::render(
        "Swarm",
        props! {
            servers => servers,
            selectedServerId => selected_id,
        },
    ))
}
