use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::sse::{Event, EventStream};
use laravel::http::{Json, StatusCode};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::server_leases;
use crate::http::dto::errors::ApiError;
use crate::jobs::SetupServer;
use crate::jobs::setup_server::expire_stale_setups;
use crate::models::{Server, ServerPolicy, ServerSetup, ServerSetupStatus, SshKey, SshKeyPolicy, User};
use crate::services::{agent, local_server, log_files};

const POLL: Duration = Duration::from_millis(400);
const MAX_STREAM: Duration = Duration::from_secs(900);

/// Queues a setup run, or returns the one already in progress.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut server: Server,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::update, &server).await?;
    local_server::repair(&mut server).await?;

    let Some(key_id) = server.ssh_key_id else {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "ssh_key_missing",
            "Server has no SSH key assigned.",
        ));
    };
    let key = SshKey::query().find_or_fail(key_id).await?;
    user.authorize(SshKeyPolicy::view, &key).await?;
    agent::ensure_token(&mut server).await?;

    let (server_id, user_id) = (server.id, user.id);
    let setup = db::transaction_with_attempts(3, async |_| {
        // Writing first serializes concurrent requests on both SQLite and Postgres...
        update!(Server::query().filter(Server::id.eq(server_id)) {
            updated_at: laravel::now(),
        })
        .await?;
        expire_stale_setups().await?;

        let active = ServerSetup::query()
            .filter(ServerSetup::server_id.eq(server_id))
            .order_by(ServerSetup::id.desc())
            .first()
            .await?
            .filter(|setup| !setup.status.is_finished());
        if let Some(setup) = active {
            return Ok(setup);
        }
        if server_leases::is_held(&Server::query().find_or_fail(server_id).await?) {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "server_busy",
                "Another operation is running on this server.",
            ));
        }

        let setup = create!(ServerSetup {
            server_id: server_id,
            user_id: user_id,
        })
        .await?;
        SetupServer { setup_id: setup.id }.dispatch().await?;

        Ok(setup)
    })
    .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "id": setup.id, "status": setup.status })),
    ))
}

/// Streams the latest setup run's output; it never starts one.
pub async fn show(Authenticated(user): Authenticated<User>, server: Server) -> laravel::Result<EventStream> {
    user.authorize(ServerPolicy::view, &server).await?;

    let latest = ServerSetup::query()
        .filter(ServerSetup::server_id.eq(server.id))
        .order_by(ServerSetup::id.desc())
        .first()
        .await?;

    Ok(EventStream::channel(async move |sender| {
        let Some(setup) = latest else {
            let body = json!({ "ok": false, "message": "No setup has been started for this server." });
            sender.send(Event::new("done", Json(body))).await?;
            return Ok(());
        };

        let deadline = tokio::time::Instant::now() + MAX_STREAM;
        let mut sent = 0usize;

        loop {
            let current = ServerSetup::query().find_or_fail(setup.id).await?;
            let (text, size) = log_files::read_from(current.log_path.as_deref(), sent).await;

            if size > sent {
                let body = json!({ "stream": "stdout", "text": text });
                sent = size;
                if sender.send(Event::new("log", Json(body))).await.is_err() {
                    return Ok(());
                }
            }

            if current.status.is_finished() {
                let ok = current.status == ServerSetupStatus::Succeeded;
                let body = json!({ "ok": ok, "message": current.message });
                sender.send(Event::new("done", Json(body))).await?;
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Ok(());
            }
            tokio::time::sleep(POLL).await;
        }
    }))
}
