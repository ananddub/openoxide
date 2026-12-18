use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use app::jobs::DeployService;
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, Deployment, DeploymentStatus, Project, Server, Service, ServiceKind,
    User,
};
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

const CHUNKS: usize = 5;
const CHUNK_EVERY: Duration = Duration::from_millis(400);

/// Stands in for the host: the image pull prints a line every 400 ms the way a slow
/// `docker compose pull` does, then exits; other commands finish at once.
async fn slow_agent(server_id: u64, deployment_id: u64, command_finished: Arc<AtomicBool>) -> laravel::Result<()> {
    loop {
        let pending = AgentCommand::query()
            .filter(AgentCommand::server_id.eq(server_id))
            .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
            .get()
            .await?;
        for mut command in pending {
            let mut output = String::new();
            if command.payload.contains("pull") {
                for n in 1..=CHUNKS {
                    output.push_str(&format!("layer {n} downloaded\n"));
                    let log_path = LogKind::AgentCommand.path(command.id);
                    log_files::write(&log_path, &output).await?;
                    update!(command {
                        status: AgentCommandStatus::Running,
                        log_path: Some(log_path.as_str()),
                    })
                    .await?;
                    tokio::time::sleep(CHUNK_EVERY).await;
                }
                command_finished.store(true, Ordering::SeqCst);
            } else {
                output.push_str("running|0|");
            }
            let log_path = LogKind::AgentCommand.path(command.id);
            log_files::write(&log_path, &output).await?;
            update!(command {
                status: AgentCommandStatus::Succeeded,
                exit_code: Some(0),
                log_path: Some(log_path.as_str()),
                finished_at: Some(laravel::now()),
            })
            .await?;
        }
        let deployment = Deployment::query().find_or_fail(deployment_id).await?;
        if matches!(
            deployment.status,
            DeploymentStatus::Succeeded | DeploymentStatus::Failed
        ) {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// Follows the deployment the way the browser does while the command is still running.
async fn follower(
    app: &Application,
    user: &User,
    deployment_id: u64,
    command_finished: Arc<AtomicBool>,
) -> laravel::Result<(String, usize)> {
    let broadcasts = laravel::broadcast::fake();
    let mut followed = String::new();
    let mut live_broadcasts = 0;
    loop {
        let url = format!("/deployments/{deployment_id}/logs?from={}", followed.len());
        let response = app.get(&url).header("accept", "application/json").acting_as(user).await;
        let delta = response.assert_ok().json();
        followed.push_str(delta["text"].as_str().unwrap_or_default());

        if !command_finished.load(Ordering::SeqCst) {
            live_broadcasts = broadcasts.broadcast_named("deployment.log").len();
        }
        if delta["done"].as_bool() == Some(true) {
            return Ok((followed, live_broadcasts));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[laravel::test]
async fn a_slow_command_streams_into_the_log_before_it_finishes(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Deployer",
        email: "stream@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "deploy-node",
        host: "10.0.0.9",
    })
    .await?;
    update!(server {
        agent_status: AgentStatus::Connected,
        last_heartbeat_at: Some(laravel::now()),
        agent_arch: Some("x86_64"),
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "deploy-project",
        slug: "deploy-stream",
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "db",
        kind: ServiceKind::Database,
        image: Some("postgres:17-alpine"),
        port: 5432,
    })
    .await?;
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Queued,
    })
    .await?;

    let finished = Arc::new(AtomicBool::new(false));
    let job = DeployService {
        deployment_id: deployment.id,
    };
    let (result, agent, followed) = tokio::join!(
        job.handle(),
        slow_agent(server.id, deployment.id, finished.clone()),
        follower(&app, &user, deployment.id, finished.clone()),
    );
    result?;
    agent?;
    let (followed, broadcasts_before_finish) = followed?;

    // The endpoint handed out the same text the database ends with, assembled from deltas.
    let saved = Deployment::query().find_or_fail(deployment.id).await?;
    assert_eq!(saved.status, DeploymentStatus::Succeeded);
    // The final heading rewrite is the one change the page picks up from the saved copy.
    let saved_logs = saved.logs().await;
    assert_eq!(followed.replacen("Deploying via", "Deployed via", 1), saved_logs);
    assert!(followed.contains("layer 5 downloaded"));

    // Several lines had already been broadcast while the command was still running.
    assert!(
        broadcasts_before_finish >= 3,
        "only {broadcasts_before_finish} broadcasts arrived before the command exited"
    );

    Ok(())
}
