use app::events::{AgentRecovered, AgentStale};
use app::jobs::{CheckAgentHeartbeat, PruneAgentCommands, PruneServerMetrics, RecoverAgent};
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, Server, ServerMetric, ServerSetup, ServerSetupStatus, ServerStatus,
    User,
};
use app::services::agent;
use laravel::event;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::{Dates, ToSpan};

async fn connected_server(email: &str, heartbeat_age_seconds: i64) -> laravel::Result<Server> {
    let user = create!(User {
        name: "Monitor Owner",
        email: email,
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "monitored",
        host: "10.0.0.9",
    })
    .await?;

    update!(server {
        agent_status: AgentStatus::Connected,
        status: ServerStatus::Online,
        agent_connected_at: Some(laravel::now()),
        last_heartbeat_at: Some(laravel::now().minus(heartbeat_age_seconds.seconds())),
    })
    .await?;

    Ok(server)
}

#[laravel::test]
async fn stale_agents_are_marked_unreachable_and_recovery_is_queued(app: Application) -> laravel::Result<()> {
    let stale = connected_server("monitor-stale@example.com", 120).await?;
    let fresh = connected_server("monitor-fresh@example.com", 5).await?;
    let queue = queue::fake();

    app.job(CheckAgentHeartbeat).await.assert_succeeded();

    assert_eq!(
        Server::find(stale.id).await?.unwrap().agent_status,
        AgentStatus::Unreachable
    );
    assert_eq!(
        Server::find(fresh.id).await?.unwrap().agent_status,
        AgentStatus::Connected
    );
    queue.assert_pushed_times::<RecoverAgent>(1);
    queue.assert_pushed_where::<RecoverAgent>(|job| job.server_id == stale.id);

    app.job(CheckAgentHeartbeat).await.assert_succeeded();
    queue.assert_pushed_times::<RecoverAgent>(1);

    // A lost recovery is retried once its backoff has passed.
    let mut due = Server::find(stale.id).await?.unwrap();
    update!(due {
        next_recovery_at: Some(laravel::now().minus(1.seconds()))
    })
    .await?;
    app.job(CheckAgentHeartbeat).await.assert_succeeded();
    queue.assert_pushed_times::<RecoverAgent>(2);
    assert_eq!(Server::find(stale.id).await?.unwrap().recovery_attempts, 2);
    Ok(())
}

#[laravel::test]
async fn stale_checks_are_quiet_while_the_panel_boots(app: Application) -> laravel::Result<()> {
    let stale = connected_server("monitor-boot@example.com", 120).await?;
    laravel::cache::put(
        "agent:panel_started_at",
        laravel::now().timestamp().as_second(),
        1.hour(),
    )
    .await?;
    assert!(agent::panel_is_booting().await);
    let queue = queue::fake();

    app.job(CheckAgentHeartbeat).await.assert_succeeded();

    assert_eq!(
        Server::find(stale.id).await?.unwrap().agent_status,
        AgentStatus::Connected
    );
    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn unrecoverable_servers_alert_exactly_once(app: Application) -> laravel::Result<()> {
    let mut server = connected_server("monitor-down@example.com", 300).await?;
    update!(server {
        agent_status: AgentStatus::Unreachable
    })
    .await?;
    let events = event::fake();

    app.job(RecoverAgent { server_id: server.id }).await.assert_succeeded();
    app.job(RecoverAgent { server_id: server.id }).await.assert_succeeded();

    let down = Server::find(server.id).await?.unwrap();
    assert_eq!(down.status, ServerStatus::Offline);
    assert!(down.stale_alerted_at.is_some());
    assert_eq!(
        down.agent_error.as_deref(),
        Some("No SSH key is attached for recovery"),
        "the UI must be able to show why recovery failed"
    );
    events.assert_dispatched_times::<AgentStale>(1);
    events.assert_not_dispatched::<AgentRecovered>();
    Ok(())
}

#[laravel::test]
async fn live_agents_are_not_recovered(app: Application) -> laravel::Result<()> {
    let server = connected_server("monitor-live@example.com", 3).await?;
    let events = event::fake();

    app.job(RecoverAgent { server_id: server.id }).await.assert_succeeded();

    assert_eq!(Server::find(server.id).await?.unwrap().status, ServerStatus::Online);
    events.assert_not_dispatched::<AgentStale>();
    Ok(())
}

#[laravel::test]
async fn unanswered_commands_time_out(app: Application) -> laravel::Result<()> {
    let server = connected_server("monitor-commands@example.com", 3).await?;
    let mut old = create!(AgentCommand {
        server_id: server.id,
        kind: "ping",
        payload: "{}",
    })
    .await?;
    update!(old {
        created_at: laravel::now().minus(10.minutes())
    })
    .await?;
    let fresh = create!(AgentCommand {
        server_id: server.id,
        kind: "ping",
        payload: "{}",
    })
    .await?;

    app.job(CheckAgentHeartbeat).await.assert_succeeded();

    assert_eq!(
        AgentCommand::find(old.id).await?.unwrap().status,
        AgentCommandStatus::Timeout
    );
    assert_eq!(
        AgentCommand::find(fresh.id).await?.unwrap().status,
        AgentCommandStatus::Pending
    );
    Ok(())
}

#[laravel::test]
async fn old_metrics_are_pruned(app: Application) -> laravel::Result<()> {
    let server = connected_server("monitor-prune@example.com", 3).await?;
    for age in [30.days(), 1.hour()] {
        create!(ServerMetric {
            server_id: server.id,
            cpu_percent: 1.0,
            mem_used: 1,
            mem_total: 2,
            disk_used: 1,
            disk_total: 2,
            load1: 0.1,
            recorded_at: laravel::now().minus(age),
        })
        .await?;
    }

    app.job(PruneServerMetrics).await.assert_succeeded();

    let left = ServerMetric::query()
        .filter(ServerMetric::server_id.eq(server.id))
        .get()
        .await?;
    assert_eq!(left.len(), 1);
    Ok(())
}

#[laravel::test]
async fn finished_agent_commands_are_pruned_by_age(app: Application) -> laravel::Result<()> {
    let server = connected_server("monitor-commands@example.com", 3).await?;
    for (kind, status, age) in [
        ("exec", AgentCommandStatus::Succeeded, 2.days()),
        ("exec", AgentCommandStatus::Succeeded, 1.hour()),
        ("docker_ps", AgentCommandStatus::Failed, 2.days()),
        ("docker_ps", AgentCommandStatus::Failed, 30.days()),
        ("exec", AgentCommandStatus::Pending, 30.days()),
    ] {
        create!(AgentCommand {
            server_id: server.id,
            kind: kind,
            payload: "{}",
            status: status,
            created_at: laravel::now().minus(age),
        })
        .await?;
    }

    app.job(PruneAgentCommands).await.assert_succeeded();

    let left = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(server.id))
        .order_by(AgentCommand::id.asc())
        .get()
        .await?;
    let left: Vec<_> = left
        .iter()
        .map(|command| (command.kind.as_str(), command.status))
        .collect();
    assert_eq!(
        left,
        [
            ("exec", AgentCommandStatus::Succeeded),
            ("docker_ps", AgentCommandStatus::Failed),
            ("exec", AgentCommandStatus::Pending),
        ]
    );
    Ok(())
}

#[laravel::test]
async fn the_agent_schedule_is_registered(app: Application) -> laravel::Result<()> {
    app.command("schedule:list")
        .await
        .assert_successful()
        .assert_output_contains("agent-heartbeat")
        .assert_output_contains("PruneServerMetrics")
        .assert_output_contains("PruneAgentCommands")
        .assert_output_contains("ReconcileAgentVersions");
    Ok(())
}

#[laravel::test]
async fn setups_lost_with_their_job_expire(app: Application) -> laravel::Result<()> {
    let server = connected_server("monitor-setup@example.com", 3).await?;
    let mut lost = create!(ServerSetup {
        server_id: server.id,
        user_id: server.user_id,
    })
    .await?;
    update!(lost {
        updated_at: laravel::now().minus(1.hours())
    })
    .await?;

    app.job(CheckAgentHeartbeat).await.assert_succeeded();

    let setup = ServerSetup::query().find_or_fail(lost.id).await?;
    assert_eq!(setup.status, ServerSetupStatus::Failed);
    Ok(())
}
