use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::dto::swarm::StoreSwarmSync;
use crate::models::{Server, User, Workspace};
use crate::services::swarm_snapshots;

/// Reads the Swarm of the given servers again. A server that is already syncing is not queued twice;
/// every session gets the result over the socket either way.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StoreSwarmSync>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    let scope = Workspace::active(&user).await?.scope();
    let owned = Server::query()
        .filter(crate::in_workspace!(Server, scope) & Server::id.is_in(input.server_ids))
        .get()
        .await?;
    let mut pending = Vec::new();
    for server in owned {
        if swarm_snapshots::request(server.id, true).await?.pending() {
            pending.push(server.id);
        }
    }

    Ok((StatusCode::ACCEPTED, Json(json!({ "pending": pending }))))
}
