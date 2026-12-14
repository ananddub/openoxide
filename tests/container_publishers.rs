//! Which SSH-routed servers this process publishes container usage for.

use app::models::{Server, ServerTransport, User};
use app::services::containers::{self, SshPublishers};
use laravel::cache;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn app_with_reverb() -> Application {
    app::testing::configure()
        .with_envs([
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "panel"),
            ("REVERB_APP_KEY", "key"),
            ("REVERB_APP_SECRET", "secret"),
        ])
        .create()
}

fn channels(names: &[&str]) -> Value {
    let channels: serde_json::Map<String, Value> = names.iter().map(|name| (name.to_string(), json!({}))).collect();
    json!({ "channels": channels })
}

async fn published() -> laravel::Result<Vec<u64>> {
    containers::publish_over_ssh().await?;
    Ok(laravel::resolve::<SshPublishers>().await?.servers().await)
}

/// Whether this process could take the server's publisher lock.
async fn lock_is_free(server_id: u64) -> laravel::Result<bool> {
    let lock = cache::lock(
        &format!("servers.{server_id}.containers.publisher"),
        laravel::time::ToSpan::seconds(1),
    )?;
    let free = lock.acquire().await?;
    if free {
        lock.release().await?;
    }
    Ok(free)
}

#[laravel::test(app = app_with_reverb)]
async fn watched_ssh_servers_are_published_until_the_last_viewer_leaves() -> laravel::Result<()> {
    let user = create!(User {
        name: "Viewer",
        email: "viewer@example.com",
        password: "password123",
    })
    .await?;
    let mut servers = Vec::new();
    for (name, transport) in [
        ("ssh", ServerTransport::Ssh),
        ("offline-auto", ServerTransport::Auto),
        ("agent-only", ServerTransport::Agent),
        ("unwatched", ServerTransport::Ssh),
    ] {
        let server = create!(Server {
            user_id: user.id,
            name: name,
            host: "127.0.0.1",
            transport: transport,
        })
        .await?;
        servers.push(server.id);
    }
    let [ssh, auto, agent, unwatched] = servers[..] else {
        unreachable!()
    };
    let watched: Vec<String> = [ssh, auto, agent]
        .iter()
        .map(|id| format!("private-servers.{id}"))
        .collect();
    let watched: Vec<&str> = watched.iter().map(String::as_str).collect();

    let http = client::fake().with(
        "*/channels?*",
        client::sequence()
            .push(channels(&watched))
            .push(client::failed_connection())
            .push(channels(&watched[..1]))
            .push(channels(&[])),
    );

    assert_eq!(published().await?, [ssh, auto]);
    assert!(!lock_is_free(ssh).await?);
    assert!(lock_is_free(agent).await? && lock_is_free(unwatched).await?);
    // Reverb not answering is not the viewers leaving.
    assert_eq!(published().await?, [ssh, auto]);
    assert_eq!(published().await?, [ssh]);
    assert!(lock_is_free(auto).await?);
    assert_eq!(published().await?, Vec::<u64>::new());
    assert!(lock_is_free(ssh).await?);
    http.assert_sent(|request| request.url().contains("filter_by_prefix=private-servers."));
    Ok(())
}

#[laravel::test(app = app_with_reverb)]
async fn a_server_published_by_another_process_is_left_to_it() -> laravel::Result<()> {
    let user = create!(User {
        name: "Second Viewer",
        email: "second-viewer@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "ssh",
        host: "127.0.0.1",
        transport: ServerTransport::Ssh,
    })
    .await?;
    let other = cache::lock(
        &format!("servers.{}.containers.publisher", server.id),
        laravel::time::ToSpan::seconds(10),
    )?;
    assert!(other.acquire().await?);
    let channel = format!("private-servers.{}", server.id);
    let _http = client::fake().with("*/channels?*", channels(&[&channel]));

    assert_eq!(published().await?, Vec::<u64>::new());
    Ok(())
}
