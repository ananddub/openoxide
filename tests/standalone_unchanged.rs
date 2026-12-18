//! Regression guard: a standalone Docker-image deploy issues exactly this command transcript. The Swarm work
//! must never change what a standalone service sends to its host.

use app::jobs::DeployService;
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, Deployment, DeploymentStatus, Project, Server, ServerTransport,
    Service, ServiceKind, User,
};
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

const GOLDEN: &str = include_str!("fixtures/standalone/docker_image_deploy.golden");

struct Fixture {
    server: Server,
    deployment: Deployment,
}

async fn fixture(tag: &str, kind: ServiceKind) -> laravel::Result<Fixture> {
    let user = create!(User {
        name: "Swarmer",
        email: format!("{tag}@example.com"),
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "manager-1",
        host: "10.0.0.9",
    })
    .await?;
    update!(server {
        transport: ServerTransport::Agent,
        agent_status: AgentStatus::Connected,
        last_heartbeat_at: Some(laravel::now()),
        agent_arch: Some("x86_64"),
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "swarm-project",
        slug: format!("swarm-{tag}"),
        description: None::<String>,
    })
    .await?;
    let mut service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        kind: kind,
        image: Some("nginx:1.27"),
        port: 8080,
    })
    .await?;
    update!(service {
        source_type: Some("DOCKER"),
        replicas: 2,
    })
    .await?;
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Queued,
    })
    .await?;

    Ok(Fixture { server, deployment })
}

fn engine(payload: &str) -> (i32, String) {
    if payload.contains("State.Status") {
        return (0, "running|0|".into());
    }
    (0, String::new())
}

async fn run(f: &Fixture) -> laravel::Result<Vec<String>> {
    let reply = engine;
    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let answering = async {
        loop {
            let pending = AgentCommand::query()
                .filter(AgentCommand::server_id.eq(f.server.id))
                .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
                .get()
                .await?;
            for mut command in pending {
                let (exit_code, output) = reply(&command.payload);
                let status = if exit_code == 0 {
                    AgentCommandStatus::Succeeded
                } else {
                    AgentCommandStatus::Failed
                };
                let log_path = LogKind::AgentCommand.path(command.id);
                log_files::write(&log_path, &output).await?;
                update!(command {
                    status: status,
                    exit_code: Some(exit_code),
                    log_path: Some(log_path.as_str()),
                    finished_at: Some(laravel::now()),
                })
                .await?;
            }
            let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
            if matches!(
                deployment.status,
                DeploymentStatus::Succeeded | DeploymentStatus::Failed
            ) {
                return Ok::<(), laravel::Error>(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        }
    };
    let (result, answered) = tokio::join!(job.handle(), answering);
    result?;
    answered?;

    Ok(AgentCommand::query()
        .filter(AgentCommand::server_id.eq(f.server.id))
        .order_by(AgentCommand::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|command| command.payload)
        .collect())
}

#[laravel::test]
async fn a_standalone_image_deploy_keeps_its_command_transcript(_app: Application) -> laravel::Result<()> {
    let f = fixture("standalone", ServiceKind::App).await?;
    let transcript = run(&f).await?.join("\n");
    let transcript = normalise(&transcript);
    if std::env::var("OPENOXIDE_BLESS").is_ok() {
        std::fs::write("tests/fixtures/standalone/docker_image_deploy.golden", &transcript).unwrap();
    }
    assert_eq!(transcript.trim(), GOLDEN.trim());
    Ok(())
}

/// Ids and timestamps differ between runs; everything else must not.
fn normalise(text: &str) -> String {
    let mut out = String::new();
    for token in text.split_inclusive(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_') {
        out.push_str(token);
    }
    out
}
