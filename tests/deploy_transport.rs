use app::jobs::DeployService;
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, Deployment, DeploymentStatus, Environment, Project, Server,
    ServerTransport, Service, ServiceKind, ServiceStatus, User,
};
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

struct Fixture {
    user: User,
    service: Service,
    server: Server,
    deployment: Deployment,
}

async fn fixture(tag: &str, live: bool, transport: ServerTransport) -> laravel::Result<Fixture> {
    let user = create!(User {
        name: "Deployer",
        email: format!("{tag}@example.com"),
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "deploy-node",
        host: "10.0.0.9",
    })
    .await?;
    update!(server { transport: transport }).await?;
    if live {
        update!(server {
            agent_status: AgentStatus::Connected,
            last_heartbeat_at: Some(laravel::now()),
            agent_arch: Some("x86_64"),
        })
        .await?;
    }
    let project = create!(Project {
        user_id: user.id,
        name: "deploy-project",
        slug: format!("deploy-{tag}"),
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

    Ok(Fixture {
        user,
        service,
        server,
        deployment,
    })
}

/// Stands in for the connected agent: completes every queued command with exit 0.
async fn answer_commands(server_id: u64, deployment_id: u64) -> laravel::Result<()> {
    answer_commands_with(server_id, deployment_id, |_| (0, "running|0|".to_string())).await
}

/// Like [`answer_commands`], with the exit code and output chosen from each command's payload.
async fn answer_commands_with(
    server_id: u64,
    deployment_id: u64,
    reply: impl Fn(&str) -> (i32, String),
) -> laravel::Result<()> {
    loop {
        let pending = AgentCommand::query()
            .filter(AgentCommand::server_id.eq(server_id))
            .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
            .get()
            .await?;
        for mut command in pending {
            let (exit_code, output) = reply(&command.payload);
            let status = match exit_code {
                0 => AgentCommandStatus::Succeeded,
                _ => AgentCommandStatus::Failed,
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
        let deployment = Deployment::query().find_or_fail(deployment_id).await?;
        if matches!(
            deployment.status,
            DeploymentStatus::Succeeded | DeploymentStatus::Failed
        ) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[laravel::test]
async fn deploys_through_the_live_agent(_app: Application) -> laravel::Result<()> {
    let mut f = fixture("agent-path", true, ServerTransport::Auto).await?;
    create!(Environment {
        project_id: f.service.project_id,
        name: "production",
        env_vars_encrypted: Some("SHARED_ONLY=available\nOVERRIDE=shared"),
    })
    .await?;
    update!(f.service {
        env_vars_encrypted: Some("OVERRIDE=service"),
    })
    .await?;

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands(f.server.id, f.deployment.id));
    result?;
    answered?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Succeeded);
    assert!(deployment.logs().await.contains("Deployed via gRPC host"));

    let commands = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(f.server.id))
        .get()
        .await?;
    assert!(!commands.is_empty());
    assert!(commands.iter().all(|c| c.kind == "exec"));
    let docker_run = commands
        .iter()
        .find(|command| command.payload.contains("OVERRIDE=service"))
        .expect("docker run should pass the service override");
    assert!(docker_run.payload.contains("SHARED_ONLY=available"));
    assert!(!docker_run.payload.contains("OVERRIDE=shared"));
    Ok(())
}

#[laravel::test]
async fn falls_back_to_ssh_when_the_agent_is_offline(_app: Application) -> laravel::Result<()> {
    let f = fixture("ssh-fallback", false, ServerTransport::Auto).await?;
    let broadcasts = laravel::broadcast::fake();

    DeployService {
        deployment_id: f.deployment.id,
    }
    .handle()
    .await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    assert!(deployment.logs().await.contains("no SSH key attached for fallback"));

    let queued = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(f.server.id))
        .get()
        .await?;
    assert!(queued.is_empty(), "nothing may be queued for an offline agent");

    let channel = format!("private-user.{}", f.user.id);
    let deployment_invalidations = broadcasts
        .broadcast_named("dashboard.invalidated")
        .into_iter()
        .filter(|event| event.payload["scope"] == "deployments")
        .collect::<Vec<_>>();
    assert_eq!(deployment_invalidations.len(), 2);
    for event in deployment_invalidations {
        assert_eq!(event.channels, [channel.as_str()]);
        assert_eq!(
            event.payload,
            serde_json::json!({
                "scope": "deployments",
                "id": f.deployment.id,
                "project_id": f.service.project_id,
                "service_id": f.service.id,
            })
        );
    }
    Ok(())
}

#[laravel::test]
async fn agent_only_servers_never_fall_back(_app: Application) -> laravel::Result<()> {
    let f = fixture("agent-only", false, ServerTransport::Agent).await?;

    DeployService {
        deployment_id: f.deployment.id,
    }
    .handle()
    .await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    assert!(deployment.logs().await.contains("Agent is not connected"));
    Ok(())
}

#[laravel::test]
async fn ssh_pinned_servers_skip_a_live_agent(_app: Application) -> laravel::Result<()> {
    let f = fixture("ssh-pinned", true, ServerTransport::Ssh).await?;

    DeployService {
        deployment_id: f.deployment.id,
    }
    .handle()
    .await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    assert!(deployment.logs().await.contains("no SSH key"));
    let queued = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(f.server.id))
        .get()
        .await?;
    assert!(queued.is_empty());
    Ok(())
}

#[laravel::test]
async fn cancelling_stops_a_running_deployment(app: Application) -> laravel::Result<()> {
    let f = fixture("cancel-mid-run", true, ServerTransport::Auto).await?;
    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    // Nothing answers the agent command, so only the cancellation can end the job.
    let cancel = async {
        while !AgentCommand::query()
            .filter(AgentCommand::server_id.eq(f.server.id))
            .exists()
            .await?
        {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        app.post(format!("/deployments/{}/cancel", f.deployment.id))
            .acting_as(&f.user)
            .await
            .assert_redirect();
        Ok::<(), laravel::Error>(())
    };

    let (result, cancelled) = tokio::time::timeout(std::time::Duration::from_secs(10), async {
        tokio::join!(job.handle(), cancel)
    })
    .await
    .expect("the job should stop once cancelled");
    result?;
    cancelled?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Cancelled);
    let service = Service::query().find_or_fail(f.service.id).await?;
    assert_eq!(service.status, ServiceStatus::Idle);
    Ok(())
}

async fn payloads(server_id: u64) -> laravel::Result<Vec<String>> {
    let commands = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(server_id))
        .order_by(AgentCommand::id.asc())
        .get()
        .await?;
    Ok(commands.into_iter().map(|command| command.payload).collect())
}

#[laravel::test]
async fn a_failed_candidate_restores_the_previous_container(_app: Application) -> laravel::Result<()> {
    let f = fixture("rollback", true, ServerTransport::Auto).await?;
    let name = format!("openoxide-svc-{}", f.service.id);
    let renamed = std::cell::Cell::new(false);
    // The service is already running; the replacement exits as soon as it starts.
    let reply = |payload: &str| {
        if payload.contains(r#""rename""#) {
            renamed.set(true);
        }
        let output = if payload.contains(r#""inspect""#) {
            "exited|0|".to_string()
        } else if payload.contains(&format!("name=^/{name}-previous$")) {
            if renamed.get() {
                format!("{name}-previous")
            } else {
                String::new()
            }
        } else if payload.contains(r#""ls""#) {
            name.clone()
        } else {
            String::new()
        };
        (0, output)
    };

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands_with(f.server.id, f.deployment.id, reply));
    result?;
    answered?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    let commands = payloads(f.server.id).await?;
    let position = |needle: &str| commands.iter().position(|payload| payload.contains(needle));
    let run = position(r#""run""#).expect("a candidate is started");
    assert!(position(r#""rename""#).expect("the old container is set aside") < run);
    let last = commands.last().expect("commands ran");
    assert!(
        last.contains(r#""start""#),
        "the previous container is started again: {last}"
    );
    Ok(())
}

#[laravel::test]
async fn a_database_that_fails_to_boot_reports_its_container_logs(_app: Application) -> laravel::Result<()> {
    let f = fixture("boot-logs", true, ServerTransport::Auto).await?;
    let reply = |payload: &str| {
        let output = if payload.contains(r#""inspect""#) {
            "restarting|1|"
        } else if payload.contains(r#""logs""#) {
            "initdb: could not change permissions"
        } else {
            ""
        };
        (0, output.to_string())
    };

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands_with(f.server.id, f.deployment.id, reply));
    result?;
    answered?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    let logs = deployment.logs().await;
    assert!(logs.contains("initdb: could not change permissions"), "{logs}");
    assert!(logs.contains("Container failed to start"), "{logs}");
    Ok(())
}

#[laravel::test]
async fn a_database_without_a_password_is_given_one(_app: Application) -> laravel::Result<()> {
    let f = fixture("generated-password", true, ServerTransport::Auto).await?;

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands(f.server.id, f.deployment.id));
    result?;
    answered?;

    let service = Service::query().find_or_fail(f.service.id).await?;
    let password = service.db_password_encrypted.expect("a password is stored");
    let variable = format!("POSTGRES_PASSWORD={}", password.as_str());
    assert!(payloads(f.server.id).await?.iter().any(|p| p.contains(&variable)));
    Ok(())
}

#[laravel::test]
async fn redeploying_an_app_follows_the_configured_remote(_app: Application) -> laravel::Result<()> {
    let mut f = fixture("redeploy", true, ServerTransport::Auto).await?;
    update!(f.service {
        kind: ServiceKind::App,
        repo_url: Some("https://example.com/new-remote.git"),
        branch: "main",
    })
    .await?;

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands(f.server.id, f.deployment.id));
    result?;
    answered?;

    let commands = payloads(f.server.id).await?;
    let has = |needle: &str| commands.iter().any(|payload| payload.contains(needle));
    assert!(has(
        r#""fetch","--progress","--","https://example.com/new-remote.git","main""#
    ));
    assert!(has(r#""checkout","--force","-B","main","FETCH_HEAD""#));
    assert!(has(&format!("openoxide-svc-{}:{}", f.service.id, f.deployment.id)));
    assert!(has(&format!("openoxide.service_id={}", f.service.id)));
    Ok(())
}

#[laravel::test]
async fn an_unreadable_checkout_is_not_treated_as_missing(_app: Application) -> laravel::Result<()> {
    let mut f = fixture("unreadable", true, ServerTransport::Auto).await?;
    update!(f.service {
        kind: ServiceKind::App,
        repo_url: Some("https://example.com/app.git"),
        branch: "main",
    })
    .await?;
    let reply = |payload: &str| {
        let code = if payload.contains(r#""test""#) { 126 } else { 0 };
        (code, String::new())
    };

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands_with(f.server.id, f.deployment.id, reply));
    result?;
    answered?;

    assert!(!payloads(f.server.id).await?.iter().any(|p| p.contains(r#""clone""#)));
    Ok(())
}

#[laravel::test]
async fn a_service_without_a_server_never_runs_on_the_panel(_app: Application) -> laravel::Result<()> {
    let mut f = fixture("no-server", true, ServerTransport::Auto).await?;
    update!(f.service { server_id: None::<u64> }).await?;

    DeployService {
        deployment_id: f.deployment.id,
    }
    .handle()
    .await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    assert!(deployment.logs().await.contains("no server assigned"));
    Ok(())
}

#[laravel::test]
async fn a_successful_deploy_logs_each_step_without_secrets(_app: Application) -> laravel::Result<()> {
    let mut f = fixture("step-logs", true, ServerTransport::Auto).await?;
    update!(f.service {
        db_password_encrypted: Some("hunter2-database"),
        env_vars_encrypted: Some("API_TOKEN=tok-123456"),
    })
    .await?;
    let reply = |payload: &str| {
        let output = if payload.contains(r#""inspect""#) {
            "running|0|"
        } else if payload.contains(r#""logs""#) {
            "ready to accept connections hunter2-database tok-123456"
        } else {
            ""
        };
        (0, output.to_string())
    };

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands_with(f.server.id, f.deployment.id, reply));
    result?;
    answered?;

    let logs = Deployment::query().find_or_fail(f.deployment.id).await?.logs().await;
    for expected in [
        "==> Preparing data directory",
        "==> Pulling image postgres:17-alpine",
        "==> Starting container",
        "ready to accept connections ******** ********",
        "==> Ready:",
    ] {
        assert!(logs.contains(expected), "missing {expected:?} in {logs}");
    }
    assert!(
        !logs.contains("hunter2-database") && !logs.contains("tok-123456"),
        "{logs}"
    );
    Ok(())
}

#[laravel::test]
async fn railpack_build_failure_keeps_prepare_output_without_blank_line(_app: Application) -> laravel::Result<()> {
    let mut f = fixture("railpack-fail", true, ServerTransport::Auto).await?;
    update!(f.service {
        kind: ServiceKind::App,
        image: None::<String>,
        repo_url: Some("https://github.com/example/app.git"),
        branch: "main",
        build_type: Some("RAILPACK"),
        port: 3000,
    })
    .await?;

    let reply = |payload: &str| {
        if payload.contains(r#""program":"railpack""#) {
            (0, "railpack plan prepared\n".to_string())
        } else if payload.contains(r#""program":"docker""#) && payload.contains(r#""image""#) {
            (1, "buildkit frontend failed to pull".to_string())
        } else {
            (0, String::new())
        }
    };

    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let (result, answered) = tokio::join!(job.handle(), answer_commands_with(f.server.id, f.deployment.id, reply));
    result?;
    answered?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    let logs = deployment.logs().await;
    assert!(logs.contains("railpack plan prepared"), "{logs}");
    assert!(logs.contains("Railpack build failed:"), "{logs}");
    assert!(logs.contains("buildkit frontend failed to pull"), "{logs}");
    assert!(!logs.contains("\n\nRailpack build failed:"), "{logs}");
    Ok(())
}

#[laravel::test]
async fn failed_hook_explains_lost_worker_without_blank_line(_app: Application) -> laravel::Result<()> {
    let mut f = fixture("lost-worker", true, ServerTransport::Auto).await?;
    let log_path = LogKind::Deployment.path(f.deployment.id);
    log_files::write(
        &log_path,
        "==> Deploying via gRPC host\n==> Building image openoxide-svc-19:43 with Railpack\n",
    )
    .await?;
    update!(f.deployment {
        status: DeploymentStatus::Running,
        log_path: Some(log_path.as_str()),
    })
    .await?;

    let error = laravel::Error::msg(
        "`app::jobs::deploy_service::DeployService` has been attempted more than its 1 `tries` allow",
    );
    DeployService {
        deployment_id: f.deployment.id,
    }
    .failed(&error)
    .await?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    let logs = deployment.logs().await;
    assert!(
        logs.contains("==> Building image openoxide-svc-19:43 with Railpack\nDeployment failed:"),
        "{logs}"
    );
    assert!(!logs.contains("\n\n"), "{logs}");
    assert!(
        logs.contains("the worker stopped or lost its lease before the previous step finished"),
        "{logs}"
    );
    Ok(())
}

/// Like [`answer_commands_with`], but a command `reply` returns `None` for is never answered.
/// Runs `during` once, when the first such command arrives.
async fn answer_until_settled(
    server_id: u64,
    deployment_id: u64,
    reply: impl Fn(&str) -> Option<(i32, String)>,
    during: impl AsyncFnOnce() -> laravel::Result<()>,
) -> laravel::Result<()> {
    let mut during = Some(during);
    loop {
        let pending = AgentCommand::query()
            .filter(AgentCommand::server_id.eq(server_id))
            .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
            .get()
            .await?;
        for mut command in pending {
            let Some((exit_code, output)) = reply(&command.payload) else {
                if let Some(during) = during.take() {
                    during().await?;
                }
                continue;
            };
            let status = match exit_code {
                0 => AgentCommandStatus::Succeeded,
                _ => AgentCommandStatus::Failed,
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
        let deployment = Deployment::query().find_or_fail(deployment_id).await?;
        if matches!(
            deployment.status,
            DeploymentStatus::Succeeded | DeploymentStatus::Failed
        ) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

/// The host's side of a rollout: `replacing` says whether a container is already there.
struct Host {
    name: String,
    replacing: bool,
    renamed: std::cell::Cell<bool>,
    started: std::cell::Cell<bool>,
}

impl Host {
    fn new(service_id: u64, replacing: bool) -> Self {
        Self {
            name: format!("openoxide-svc-{service_id}"),
            replacing,
            renamed: Default::default(),
            started: Default::default(),
        }
    }

    /// The new container never reports whether it is ready.
    fn reply(&self, payload: &str) -> Option<(i32, String)> {
        let name = &self.name;
        if payload.contains(r#""inspect""#) && payload.contains(".State.Status") {
            return None;
        }
        self.renamed.set(self.renamed.get() || payload.contains(r#""rename""#));
        self.started.set(self.started.get() || payload.contains(r#""run""#));
        let output = if payload.contains(&format!("name=^/{name}-previous$")) {
            self.renamed.get().then(|| format!("{name}-previous"))
        } else if payload.contains(&format!("name=^/{name}$")) {
            (self.replacing || self.started.get()).then(|| name.clone())
        } else {
            None
        };
        Some((0, output.unwrap_or_default()))
    }

    fn restores(&self, payload: &str) -> bool {
        payload.contains(&format!(r#""rename","{}-previous""#, self.name))
    }
}

/// Deploys and cancels once the new container is starting, then waits for the job to stop.
async fn cancel_mid_rollout(
    app: &Application,
    f: &Fixture,
    reply: impl Fn(&str) -> Option<(i32, String)>,
) -> laravel::Result<String> {
    let job = DeployService {
        deployment_id: f.deployment.id,
    };
    let cancel = async || {
        app.post(format!("/deployments/{}/cancel", f.deployment.id))
            .acting_as(&f.user)
            .await
            .assert_redirect();
        Ok(())
    };
    let result = tokio::time::timeout(std::time::Duration::from_secs(30), async {
        tokio::select! {
            result = job.handle() => result,
            // A cancelled deployment never becomes succeeded or failed, so this only answers.
            answered = answer_until_settled(f.server.id, f.deployment.id, reply, cancel) => answered,
        }
    })
    .await
    .expect("the job should stop once cancelled");
    result?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Cancelled);
    Ok(deployment.logs().await)
}

#[laravel::test]
async fn cancelling_a_first_rollout_removes_the_new_container(app: Application) -> laravel::Result<()> {
    let f = fixture("cancel-first", true, ServerTransport::Auto).await?;
    let host = Host::new(f.service.id, false);

    let logs = cancel_mid_rollout(&app, &f, |payload| host.reply(payload)).await?;

    let commands = payloads(f.server.id).await?;
    let run = commands.iter().position(|p| p.contains(r#""run""#)).expect("started");
    let removal = format!(r#""rm","--force","{}""#, host.name);
    assert!(commands[run..].iter().any(|p| p.contains(&removal)), "{commands:?}");
    assert!(logs.contains("Removed the new container"), "{logs}");
    Ok(())
}

#[laravel::test]
async fn a_failed_restore_after_cancel_is_logged_for_the_user(app: Application) -> laravel::Result<()> {
    let f = fixture("cancel-restore-fails", true, ServerTransport::Auto).await?;
    let host = Host::new(f.service.id, true);

    let logs = cancel_mid_rollout(&app, &f, |payload| {
        if host.restores(payload) {
            return Some((1, "name is already in use".to_string()));
        }
        host.reply(payload)
    })
    .await?;

    assert!(logs.contains("Could not undo the rollout"), "{logs}");
    assert!(logs.contains("restoring the previous container failed"), "{logs}");
    Ok(())
}

fn short_restore() -> Application {
    app::testing::configure()
        .with_env("DEPLOY_RESTORE_TIMEOUT_SECS", "3")
        .create()
}

#[laravel::test(app = short_restore)]
async fn a_restore_that_hangs_is_given_up_on(app: Application) -> laravel::Result<()> {
    let f = fixture("cancel-restore-hangs", true, ServerTransport::Auto).await?;
    let host = Host::new(f.service.id, true);

    let logs = cancel_mid_rollout(&app, &f, |payload| {
        host.reply(payload).filter(|_| !host.restores(payload))
    })
    .await?;

    assert!(logs.contains("restoring timed out after 3s"), "{logs}");
    Ok(())
}

fn short_deploy() -> Application {
    app::testing::configure()
        .with_env("DEPLOY_JOB_TIMEOUT_SECS", "10")
        .create()
}

#[laravel::test(app = short_deploy)]
async fn a_deploy_that_times_out_mid_swap_restores_the_previous_container(_app: Application) -> laravel::Result<()> {
    let f = fixture("swap-timeout", true, ServerTransport::Auto).await?;
    let host = Host::new(f.service.id, true);
    let job = DeployService {
        deployment_id: f.deployment.id,
    };

    let answers = answer_until_settled(f.server.id, f.deployment.id, |p| host.reply(p), async || Ok(()));
    let (result, answered) = tokio::join!(job.handle(), answers);
    result?;
    answered?;

    let deployment = Deployment::query().find_or_fail(f.deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Failed);
    let logs = deployment.logs().await;
    assert!(logs.contains("Restored the previous container"), "{logs}");
    assert!(logs.contains("Deployment timed out after 10s."), "{logs}");
    let commands = payloads(f.server.id).await?;
    let restore = commands.iter().position(|p| host.restores(p)).expect("renamed back");
    assert!(commands[restore..].iter().any(|p| p.contains(r#""start""#)));
    Ok(())
}
