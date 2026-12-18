use std::time::Duration;

use app::actions::server_leases;
use app::jobs::{CheckAgentHeartbeat, UpdateAgent};
use app::models::{AgentCommand, AgentCommandStatus, AgentStatus, Server, User};
use app::services::log_files::{self, LogKind};
use app::services::server_executor::ServerExecutor;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;

struct Fixture {
    owner: User,
    other: User,
    server: Server,
}

async fn fixture(tag: &str, live: bool) -> laravel::Result<Fixture> {
    let owner = create!(User {
        name: "Owner",
        email: format!("{tag}-owner@example.com"),
        password: "password123",
    })
    .await?;
    let other = create!(User {
        name: "Other",
        email: format!("{tag}-other@example.com"),
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: owner.id,
        name: "cmd-node",
        host: "10.0.0.2",
    })
    .await?;

    if live {
        update!(server {
            agent_status: AgentStatus::Connected,
            agent_connected_at: Some(laravel::now()),
            last_heartbeat_at: Some(laravel::now()),
            agent_version: Some("0.1.0"),
            agent_arch: Some("x86_64"),
        })
        .await?;
    }

    Ok(Fixture { owner, other, server })
}

#[laravel::test]
async fn commands_need_a_live_agent_and_an_owner(app: Application) -> laravel::Result<()> {
    let offline = fixture("offline", false).await?;
    app.post(format!("/servers/{}/agent-commands", offline.server.id))
        .acting_as(&offline.owner)
        .json(json!({ "kind": "docker_ps" }))
        .await
        .assert_conflict();

    let live = fixture("live", true).await?;
    app.post(format!("/servers/{}/agent-commands", live.server.id))
        .acting_as(&live.other)
        .json(json!({ "kind": "docker_ps" }))
        .await
        .assert_forbidden();

    app.post(format!("/servers/{}/agent-commands", live.server.id))
        .acting_as(&live.owner)
        .json(json!({ "kind": "rm_rf" }))
        .await
        .assert_unprocessable();
    app.post(format!("/servers/{}/agent-commands", live.server.id))
        .acting_as(&live.owner)
        .json(json!({ "kind": "docker_restart" }))
        .await
        .assert_unprocessable();

    let created = app
        .post(format!("/servers/{}/agent-commands", live.server.id))
        .acting_as(&live.owner)
        .json(json!({ "kind": "docker_logs", "name": "web", "tail": 50 }))
        .await;
    created.assert_status(201);

    let command = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(live.server.id))
        .first()
        .await?
        .expect("command row");
    assert_eq!(command.kind, "docker_logs");
    assert_eq!(command.requested_by, Some(live.owner.id));
    assert_eq!(command.status, AgentCommandStatus::Pending);
    assert!(command.payload.contains("\"name\":\"web\""));

    app.get(format!("/agent-commands/{}", command.id))
        .acting_as(&live.other)
        .await
        .assert_forbidden();
    app.get(format!("/agent-commands/{}", command.id))
        .acting_as(&live.owner)
        .await
        .assert_ok()
        .assert_json_path("kind", "docker_logs");
    Ok(())
}

#[laravel::test]
async fn command_output_streams_until_the_command_finishes(app: Application) -> laravel::Result<()> {
    let f = fixture("stream", true).await?;
    let mut command = create!(AgentCommand {
        server_id: f.server.id,
        kind: "docker_ps",
        payload: "{}",
    })
    .await?;
    let log_path = LogKind::AgentCommand.path(command.id);
    log_files::write(&log_path, "web\tnginx\tUp 2 hours\n").await?;
    update!(command {
        status: AgentCommandStatus::Succeeded,
        exit_code: Some(0),
        log_path: Some(log_path.as_str()),
    })
    .await?;

    app.get(format!("/agent-commands/{}/output", command.id))
        .acting_as(&f.other)
        .await
        .assert_forbidden();

    let stream = app
        .get(format!("/agent-commands/{}/output", command.id))
        .acting_as(&f.owner)
        .await;
    stream
        .assert_ok()
        .assert_see("event: output")
        .assert_see("nginx")
        .assert_see("event: done");
    Ok(())
}

#[laravel::test]
async fn agent_status_endpoint_and_update_job(app: Application) -> laravel::Result<()> {
    let f = fixture("status", true).await?;

    app.get(format!("/servers/{}/agent", f.server.id))
        .acting_as(&f.other)
        .await
        .assert_forbidden();
    app.get(format!("/servers/{}/agent", f.server.id))
        .acting_as(&f.owner)
        .await
        .assert_ok()
        .assert_json_path("status", "connected")
        .assert_json_path("live", true)
        .assert_json_path("version", "0.1.0");

    let queue = queue::fake();
    app.post(format!("/servers/{}/agent/upgrades", f.server.id))
        .acting_as(&f.owner)
        .await
        .assert_redirect_to("/servers");
    queue.assert_pushed_where::<UpdateAgent>(|job| job.server_id == f.server.id);
    Ok(())
}

fn reverb_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "test-app"),
            ("REVERB_APP_KEY", "test-key"),
            ("REVERB_APP_SECRET", "test-secret"),
        ])
        .create()
}

#[laravel::test(app = reverb_app)]
async fn only_the_owner_can_subscribe_to_server_channels(app: Application) -> laravel::Result<()> {
    let f = fixture("channel", true).await?;
    let channel = format!("private-servers.{}", f.server.id);

    app.post("/broadcasting/auth")
        .acting_as(&f.other)
        .form([("channel_name", channel.as_str()), ("socket_id", "1234.5678")])
        .await
        .assert_forbidden();
    app.post("/broadcasting/auth")
        .acting_as(&f.owner)
        .form([("channel_name", channel.as_str()), ("socket_id", "1234.5678")])
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn status_events_broadcast_on_the_private_server_channel(_app: Application) -> laravel::Result<()> {
    let broadcasts = laravel::broadcast::fake();

    app::events::AgentStatusChanged {
        server_id: 7,
        user_id: 1,
        status: "connected".into(),
        version: Some("0.1.0".into()),
    }
    .dispatch()
    .await?;

    broadcasts.assert_broadcasted_where::<app::events::AgentStatusChanged>(|event| {
        event.channels == ["private-servers.7"]
            && event.payload["status"] == "connected"
            && event.payload.get("user_id").is_none()
    });
    Ok(())
}

#[laravel::test]
async fn command_history_is_cursor_paginated(app: Application) -> laravel::Result<()> {
    let f = fixture("history", false).await?;
    for kind in ["docker_ps", "docker_stats"] {
        create!(AgentCommand {
            server_id: f.server.id,
            kind: kind,
            payload: "{}",
        })
        .await?;
    }
    let url = format!("/servers/{}/agent-commands?max_page_size=1", f.server.id);

    let first = app.get(&url).acting_as(&f.owner).await;
    first.assert_ok().assert_json_path("results.0.kind", "docker_stats");
    let token = first.json()["next_page_token"]
        .as_str()
        .expect("a second page")
        .to_string();

    app.get(format!("{url}&page_token={token}"))
        .acting_as(&f.owner)
        .await
        .assert_ok()
        .assert_json_path("results.0.kind", "docker_ps")
        .assert_json_path("next_page_token", serde_json::Value::Null);
    Ok(())
}

#[laravel::test]
async fn abandoning_a_mailbox_command_cancels_it(_app: Application) -> laravel::Result<()> {
    let f = fixture("abandon", true).await?;
    let executor = ServerExecutor::new(&f.server).expect("a live agent");

    for claimed in [false, true] {
        let run = executor.exec("docker", &["ps"], &[], Duration::from_secs(60));
        let claim = async {
            loop {
                let queued = AgentCommand::query()
                    .filter(AgentCommand::server_id.eq(f.server.id))
                    .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
                    .first()
                    .await?;
                if let Some(mut command) = queued {
                    if claimed {
                        update!(command {
                            status: AgentCommandStatus::Running
                        })
                        .await?;
                    }
                    return Ok::<_, laravel::Error>(command.id);
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        };
        // Giving up on `run` once the row is in the wanted state is what a cancelled deploy does.
        let id = tokio::select! {
            _ = run => panic!("nothing answers the command"),
            id = claim => id?,
        };

        let expected = if claimed {
            AgentCommandStatus::Cancelling
        } else {
            AgentCommandStatus::Failed
        };
        let mut status = AgentCommandStatus::Pending;
        for _ in 0..100 {
            status = AgentCommand::query().find_or_fail(id).await?.status;
            if status == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(status, expected);
    }
    Ok(())
}

#[laravel::test]
async fn in_flight_commands_time_out_only_when_their_lease_lapses(app: Application) -> laravel::Result<()> {
    let f = fixture("lease", true).await?;
    let mut commands = Vec::new();
    for lease_until in [laravel::now().plus(1.minutes()), laravel::now().minus(1.seconds())] {
        let mut command = create!(AgentCommand {
            server_id: f.server.id,
            kind: "exec",
            payload: "{}",
        })
        .await?;
        update!(command {
            status: AgentCommandStatus::Running,
            owner: Some("web-1"),
            lease_until: Some(lease_until),
            updated_at: laravel::now().minus(1.hours()),
        })
        .await?;
        commands.push(command.id);
    }

    app.job(CheckAgentHeartbeat).await.assert_succeeded();

    let status = async |id: u64| -> laravel::Result<AgentCommandStatus> {
        Ok(AgentCommand::query().find_or_fail(id).await?.status)
    };
    assert_eq!(status(commands[0]).await?, AgentCommandStatus::Running);
    assert_eq!(status(commands[1]).await?, AgentCommandStatus::Timeout);
    Ok(())
}

#[laravel::test]
async fn a_server_runs_one_operation_at_a_time(app: Application) -> laravel::Result<()> {
    let f = fixture("busy", true).await?;

    let nested = server_leases::holding(f.server.id, 60, async {
        app.job(UpdateAgent { server_id: f.server.id })
            .await
            .assert_released_after(1.minutes());
        app.post(format!("/servers/{}/agent/upgrades", f.server.id))
            .acting_as(&f.owner)
            .json(json!({}))
            .await
            .assert_conflict();
        server_leases::holding(f.server.id, 60, async {}).await
    })
    .await?;

    assert!(nested.expect("the first holder runs")?.is_none());
    assert!(server_leases::holding(f.server.id, 60, async {}).await?.is_some());
    Ok(())
}
