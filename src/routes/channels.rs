use laravel::broadcast::{Channels, Member};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::account_sessions::session_key;
use crate::models::{Server, ServerPolicy, User};

pub fn routes(channel: &mut Channels) {
    channel.private("servers.{server}", server);
    channel.private("user.{id}", dashboard);
    channel.presence("dashboard", dashboard_member);
}

async fn dashboard_member(user: Authenticated<User>, request: Request) -> laravel::Result<Option<Member>> {
    let key = session_key(&request.session()?.id());
    Ok(Some(Member::new(
        &key,
        json!({ "id": user.id, "name": user.name, "session_id": key }),
    )?))
}

async fn dashboard(Params(id): Params<u64>, user: Authenticated<User>) -> bool {
    id == user.id
}

async fn server(server: Server, user: Authenticated<User>) -> bool {
    user.can(ServerPolicy::view, &server).await.unwrap_or(false)
}
