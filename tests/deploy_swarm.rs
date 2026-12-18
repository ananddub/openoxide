//! Swarm deployments driven through a faked agent: the commands issued, how convergence is read, and
//! that a Swarm service never touches the standalone container path.

use std::sync::Mutex;

use app::jobs::DeployService;
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, DeployMode, Deployment, DeploymentStatus, Project, Server,
    ServerTransport, Service, ServiceKind, User,
};
use app::services::deploy::replica_lines;
use app::services::deploy::swarm::distribute::{Distribution, decide, digest_for, spreads_across_nodes};
use app::services::deploy::swarm::settings::{ModeSettings, SwarmSettings};
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

struct Fixture {
    service: Service,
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
        swarm_state: Some("active"),
        swarm_role: Some("manager"),
        swarm_node_id: Some("node1"),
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
        deploy_mode: DeployMode::Swarm,
        replicas: 2,
    })
    .await?;
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Queued,
    })
    .await?;

    Ok(Fixture {
        service,
        server,
        deployment,
    })
}

/// How the fake cluster answers `service inspect` once the stack has been deployed.
#[derive(Clone, Copy)]
enum Outcome {
    Converges,
    RollsBack,
}

fn engine(outcome: Outcome, state: &Mutex<bool>) -> impl Fn(&str) -> (i32, String) + '_ {
    move |payload: &str| {
        let has = |needle: &str| payload.contains(needle);
        let mut deployed = state.lock().unwrap();
        if has(r#""stack""#) && has(r#""deploy""#) {
            *deployed = true;
            return (0, "Creating service openoxide-svc_app".into());
        }
        if has(r#""info""#) || (has(r#""swarm""#) && has(r#""inspect""#)) {
            let info = json!({
                "LocalNodeState": "active", "ControlAvailable": true, "NodeID": "node1",
                "NodeAddr": "10.0.0.9", "Nodes": 1, "Managers": 1,
                "Cluster": { "ID": "cluster1" },
            });
            return (0, info.to_string());
        }
        if has(r#""network""#) && has(r#""inspect""#) {
            return (
                0,
                json!([{ "Id": "n1", "Name": "x", "Driver": "overlay", "Scope": "swarm" }]).to_string(),
            );
        }
        if has(r#""node""#) && has(r#""inspect""#) {
            return (
                0,
                json!([{ "ID": "node1", "Description": { "Hostname": "manager-1" } }]).to_string(),
            );
        }
        if has(r#""service""#) && has(r#""inspect""#) {
            if !*deployed {
                return (1, "Status: Error: no such service".into());
            }
            let status = match outcome {
                Outcome::Converges => json!({ "State": "completed", "StartedAt": "t0", "Message": "update completed" }),
                Outcome::RollsBack => {
                    json!({ "State": "rollback_completed", "StartedAt": "t0", "Message": "rollback completed" })
                }
            };
            let service = json!([{
                "ID": "svc1", "Version": { "Index": 5 },
                "Spec": { "Name": "s", "TaskTemplate": {
                    "ForceUpdate": 0,
                    "ContainerSpec": { "Image": format!("nginx:1.27@{DIGEST}") },
                } },
                "UpdateStatus": status,
            }]);
            return (0, service.to_string());
        }
        if has(r#""service""#) && has(r#""ps""#) {
            let task = |id: &str, state: &str, error: &str| {
                json!({ "ID": id, "Name": format!("s_app.{id}"), "Image": "nginx", "Node": "manager-1",
                    "DesiredState": "Running", "CurrentState": state, "Error": error, "Ports": "" })
                .to_string()
            };
            let rows = match outcome {
                Outcome::Converges => [
                    task("1", "Running 2 seconds ago", ""),
                    task("2", "Running 2 seconds ago", ""),
                ],
                Outcome::RollsBack => [
                    task("1", "Running 2 seconds ago", ""),
                    task("2", "Failed 1 second ago", "task: non-zero exit (1)"),
                ],
            };
            return (0, rows.join("\n"));
        }
        (0, String::new())
    }
}

async fn run(f: &Fixture, outcome: Outcome) -> laravel::Result<Vec<String>> {
    let state = Mutex::new(false);
    let reply = engine(outcome, &state);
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

fn used(commands: &[String], needles: &[&str]) -> bool {
    commands
        .iter()
        .any(|command| needles.iter().all(|needle| command.contains(needle)))
}

#[laravel::test]
async fn a_swarm_image_service_deploys_one_stack_and_waits_for_the_update_to_converge(
    _app: Application,
) -> laravel::Result<()> {
    let f = fixture("converges", ServiceKind::App).await?;
    let commands = run(&f, Outcome::Converges).await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    let logs = deployment.logs().await;
    assert_eq!(deployment.status, DeploymentStatus::Succeeded, "{logs}");
    assert!(logs.contains("converged (completed)"), "{logs}");
    assert!(logs.contains("Convergence"), "{logs}");

    assert!(used(
        &commands,
        &[
            r#""stack""#,
            r#""deploy""#,
            "--prune",
            "--with-registry-auth",
            "stack.yml"
        ]
    ));
    assert!(
        used(&commands, &["openoxide-swarm"]),
        "the overlay networks are ensured"
    );
    // None of the standalone rollout ran: no rename of an old container, no `run --name openoxide-svc-N`.
    assert!(!used(&commands, &[r#""rename""#]), "{commands:#?}");
    assert!(
        !used(&commands, &[r#""run""#, r#""--name""#, "openoxide-svc-"]),
        "{commands:#?}"
    );
    // The stack file is written through the typed file builder with 0600 permissions.
    assert!(used(&commands, &["install", "0600", "stack.yml"]), "{commands:#?}");

    assert_eq!(
        deployment.image_ref.as_deref(),
        Some(format!("nginx:1.27@{DIGEST}").as_str())
    );
    assert_eq!(deployment.swarm_update_state.as_deref(), Some("completed"));
    assert!(deployment.rollbackable);
    let service = Service::find_or_fail(f.service.id).await?;
    assert_eq!(service.swarm_image_digest.as_deref(), Some(DIGEST));
    assert_eq!(service.swarm_last_update_state.as_deref(), Some("completed"));
    Ok(())
}

#[laravel::test]
async fn a_rolled_back_update_fails_the_deployment_with_the_task_error(_app: Application) -> laravel::Result<()> {
    let f = fixture("rolls-back", ServiceKind::App).await?;
    let commands = run(&f, Outcome::RollsBack).await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    let logs = deployment.logs().await;
    assert_eq!(deployment.status, DeploymentStatus::Failed, "{logs}");
    assert!(logs.contains("Swarm service update rolled back"), "{logs}");
    assert!(logs.contains("non-zero exit (1)"), "{logs}");
    assert!(!used(&commands, &[r#""rename""#]));
    assert!(!deployment.rollbackable);
    Ok(())
}

#[laravel::test]
async fn a_worker_is_never_sent_cluster_commands(_app: Application) -> laravel::Result<()> {
    let f = fixture("worker", ServiceKind::App).await?;
    let mut server = Server::find_or_fail(f.server.id).await?;
    update!(server {
        swarm_role: Some("worker"),
        swarm_manager_server_id: None::<u64>,
    })
    .await?;
    let state = Mutex::new(false);
    let _ = engine(Outcome::Converges, &state);

    DeployService {
        deployment_id: f.deployment.id,
    }
    .handle()
    .await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    assert!(deployment.logs().await.contains("Swarm worker"));
    let sent = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(f.server.id))
        .get()
        .await?;
    assert!(sent.is_empty(), "nothing is sent to a worker: {sent:#?}");
    Ok(())
}

fn replicated(count: u64) -> SwarmSettings {
    SwarmSettings {
        mode: Some(ModeSettings::replicated(count)),
        ..SwarmSettings::default()
    }
}

#[test]
fn images_built_here_need_a_registry_unless_they_stay_on_one_node() {
    let registry = Some("registry.example.com/team/app:7");
    assert_eq!(
        decide(&replicated(3), 3, true, registry),
        Ok(Distribution::Push {
            target: "registry.example.com/team/app:7".into()
        })
    );
    let blocked = decide(&replicated(3), 3, true, None).unwrap_err();
    assert!(blocked.contains("registry"), "{blocked}");
    let global = SwarmSettings {
        mode: Some(ModeSettings::global()),
        ..SwarmSettings::default()
    };
    assert!(decide(&global, 1, true, None).is_err());
    assert_eq!(decide(&replicated(1), 1, true, None), Ok(Distribution::PinToBuildNode));
    // Pulled images need nothing, whatever the spread.
    assert_eq!(decide(&replicated(9), 9, false, None), Ok(Distribution::Pulled));
    assert!(spreads_across_nodes(&replicated(2), 1));
    assert!(!spreads_across_nodes(&SwarmSettings::default(), 1));
}

#[test]
fn registry_digests_are_matched_by_repository() {
    let digests = vec![
        format!("other.example.com/app@{DIGEST}"),
        format!("registry.example.com:5000/team/app@{DIGEST}"),
    ];
    assert_eq!(
        digest_for(&digests, "registry.example.com:5000/team/app:12").as_deref(),
        Some(DIGEST)
    );
    assert_eq!(digest_for(&digests, "registry.example.com/missing:1"), None);
}

#[test]
fn service_logs_are_narrowed_to_one_replica_by_slot_or_task_id() {
    let logs = "svc_app.1.abc123 | one\nsvc_app.2.def456 | two\nsvc_app.1.abc123 | three\nunprefixed\n";
    assert_eq!(
        replica_lines(logs, "1"),
        "svc_app.1.abc123 | one\nsvc_app.1.abc123 | three\n"
    );
    assert_eq!(replica_lines(logs, "def"), "svc_app.2.def456 | two\n");
    assert_eq!(replica_lines(logs, ""), logs);
}

#[laravel::test]
async fn a_source_built_image_on_several_replicas_is_refused_before_anything_is_built(
    _app: Application,
) -> laravel::Result<()> {
    let f = fixture("no-registry", ServiceKind::App).await?;
    let mut service = Service::find_or_fail(f.service.id).await?;
    update!(service {
        source_type: Some("GIT"),
        repo_url: Some("https://github.com/example/app.git"),
        image: None::<String>,
        replicas: 3,
    })
    .await?;
    let commands = run(&f, Outcome::Converges).await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    let logs = deployment.logs().await;
    assert_eq!(deployment.status, DeploymentStatus::Failed, "{logs}");
    assert!(logs.contains("Select a registry"), "{logs}");
    assert!(
        !used(&commands, &["git"]) && !used(&commands, &[r#""build""#]),
        "{commands:#?}"
    );
    assert!(!used(&commands, &[r#""stack""#, r#""deploy""#]));
    Ok(())
}
