use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::events::AuditRecorded;
use crate::http::handlers::servers;
use crate::models::{AgentStatus, Server, ServerMetric, ServerPolicy, SshKey, SshKeyPolicy, User};
use crate::services::agent::releases_summary;
use crate::services::agent::{self, AgentRegistry};
use crate::services::ssh_agent;

const HISTORY_POINTS: u64 = 60;

pub async fn show(
    Authenticated(user): Authenticated<User>,
    registry: Inject<AgentRegistry>,
    server: Server,
) -> laravel::Result<Json<Value>> {
    user.authorize(ServerPolicy::view, &server).await?;

    let history = ServerMetric::query()
        .filter(ServerMetric::server_id.eq(server.id))
        .order_by(ServerMetric::id.desc())
        .limit(HISTORY_POINTS)
        .get()
        .await?;

    let live = registry.latest_metrics(server.id);
    let latest = match (&live, history.first()) {
        (Some(metrics), _) => Some(serde_json::to_value(metrics)?),
        (None, Some(row)) => Some(serde_json::to_value(row)?),
        (None, None) => None,
    };
    let latest_release = match &server.agent_arch {
        Some(arch) => releases_summary(arch, server.agent_version.as_deref()).await?,
        None => None,
    };

    Ok(Json(json!({
        "status": server.agent_status,
        "live": agent::is_live(&server),
        "version": server.agent_version,
        "error": server.agent_error,
        "latest_version": latest_release,
        "arch": server.agent_arch,
        "connected_at": server.agent_connected_at,
        "last_heartbeat_at": server.last_heartbeat_at,
        "metrics": latest,
        "history": history.into_iter().rev().collect::<Vec<_>>(),
    })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, mut server: Server) -> laravel::Result<Redirect> {
    user.authorize(ServerPolicy::update, &server).await?;

    let mut note = "Agent disabled.".to_string();
    if let Some(key_id) = server.ssh_key_id {
        let key = SshKey::query().find_or_fail(key_id).await?;
        user.authorize(SshKeyPolicy::view, &key).await?;

        let removal = async {
            let session = ssh_agent::connect(&server, &key).await?;
            ssh_agent::uninstall(&session, &server).await
        };
        if let Err(error) = removal.await {
            note = format!("Agent disabled in the panel, but removing the service failed: {error}");
        }
    }

    let secret = agent::new_secret();
    update!(server {
        agent_status: AgentStatus::Disconnected,
        agent_connected_at: None::<laravel::time::Timestamp>,
        agent_version: None::<String>,
        agent_token: Some(secret.as_str()),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "server.agent_removed",
        "infrastructure",
        "server",
        Some(&server.name),
        None,
    )
    .await;

    Ok(redirect!(servers::index).with("status", note))
}
