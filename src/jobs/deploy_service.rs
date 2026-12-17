use std::time::Duration;

use laravel::db;
use laravel::model::update;
use laravel::queue::{Queueable, job};
use os::OsCli;
use tokio::time::Instant;

use crate::actions::deployments::lock_in;
use crate::config::timeouts::Timeouts;
use crate::events::DeploymentFinished;
use crate::jobs::deploy_log::DeployLog;
use crate::models::{
    Deployment, DeploymentStatus, Environment, Project, Registry, Server, Service, ServiceKind, ServiceMount,
    ServicePort, ServiceStatus,
};
use crate::services::deploy::swarm::distribute::attach_registry;
pub use crate::services::deploy::{
    ComposePlan, ComposeSource, ContainerPlan, DeployPlan, Publish, Readiness, RegistryLogin, Released, compose_plan,
    compose_service_names, container_name, merge_env, plan_deploy, readiness,
};
use crate::services::deploy::{
    RepositoryAuth, Swap, abandon_rollout, abandon_swarm, apply_options, execute, execute_swarm, generate_password,
    needs_password, registry_sign_in, released, resolve_auth, secret_values,
};
use crate::services::server_executor::{Route, ServerExecutor};
use crate::services::{routing, vault};

const CANCEL_POLL: Duration = Duration::from_secs(1);
pub const NO_SERVER: &str = "Service has no server assigned. Pick a server before deploying.";

#[derive(Queueable)]
pub struct DeployService {
    pub deployment_id: u64,
}

/// Resolves once the deployment is no longer running: cancelled, or force-deleted.
async fn cancelled(deployment_id: u64) {
    loop {
        tokio::time::sleep(CANCEL_POLL).await;
        match Deployment::find(deployment_id).await {
            Ok(Some(deployment)) if deployment.status == DeploymentStatus::Running => {}
            Ok(_) => return,
            Err(error) => tracing::warn!(deployment_id, %error, "could not check for cancellation"),
        }
    }
}

struct Outcome {
    released: Released,
    logs: String,
    error: Option<String>,
}

enum Stopped {
    Cancelled,
    TimedOut,
}

/// Deploys through the service's server (the live gRPC host, otherwise SSH); `None` once cancelled.
/// There is deliberately no local fallback: a service without a server is never run on the panel.
async fn deploy(
    service: &Service,
    env_text: &str,
    deployment_id: u64,
    rollback_of: Option<u64>,
    deadline: Instant,
) -> laravel::Result<Option<Outcome>> {
    let refused = |error: String| Outcome {
        released: Released::default(),
        logs: error.clone(),
        error: Some(error),
    };
    let Some(server_id) = service.server_id else {
        return Ok(Some(refused(NO_SERVER.to_string())));
    };
    let mut server = Server::query().find_or_fail(server_id).await?;
    // Cluster commands run on a manager, never on the worker the service happens to name.
    if service.on_swarm() {
        server = match server.control_server().await {
            Ok(control) => control,
            Err(error) => return Ok(Some(refused(error))),
        };
    }
    let ports = ServicePort::query()
        .filter(ServicePort::service_id.eq(service.id))
        .order_by(ServicePort::id.asc())
        .get()
        .await?;
    let mounts = ServiceMount::query()
        .filter(ServiceMount::service_id.eq(service.id))
        .order_by(ServiceMount::id.asc())
        .get()
        .await?;
    let owner = Project::query().find_or_fail(service.project_id).await?.user_id;
    let rollback = match rollback_of {
        Some(id) => match Deployment::find(id).await? {
            Some(source) if source.service_id == service.id => Some(Released {
                image_ref: source.image_ref,
                compose_snapshot: source.compose_snapshot,
                commit_sha: source.commit_sha,
                runtime: None,
                swarm: None,
            }),
            _ => {
                return Ok(Some(refused(
                    "The deployment to roll back to no longer exists.".to_string(),
                )));
            }
        },
        None => None,
    };
    let prepared = async {
        let compose_file = service.kind == ServiceKind::Compose
            && !service
                .compose_type
                .as_deref()
                .is_some_and(|kind| kind.eq_ignore_ascii_case("stack"));
        let (env_text, vault_secrets) = vault::resolve_references(owner, env_text, compose_file).await?;
        let mut plan = plan_deploy(service, &env_text, deployment_id)?;
        let registry = registry_login(service, owner).await?;
        if let (Some(registry), DeployPlan::Image { container }) = (&registry, &mut plan) {
            container.image = registry.qualify(&container.image);
        }
        apply_options(&mut plan, service, &ports, &mounts)?;
        if let Some(registry) = &registry {
            attach_registry(&mut plan, registry);
        }
        if let Some(release) = &rollback {
            plan = plan.rolled_back(release)?;
        }
        let auth = resolve_auth(service, &plan).await?;
        let server_executor = ServerExecutor::new(&server)?;
        let via = match server_executor.route() {
            Route::Grpc => "gRPC host",
            Route::Ssh => "SSH",
        };
        let executor = server_executor.command_executor().await?;
        let mut secrets = secret_values(service, &env_text);
        secrets.extend(vault_secrets.into_iter().filter(|secret| secret.len() >= 3));
        secrets.extend(registry.iter().map(|registry| registry.password.clone()));
        Ok::<_, String>((plan, auth, registry, server_executor, executor, via, secrets))
    }
    .await;
    let (plan, auth, registry, server_executor, executor, via, mut secrets) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => return Ok(Some(refused(error))),
    };

    secrets.extend(auth.iter().flat_map(RepositoryAuth::secrets));
    let mut log = DeployLog::new(deployment_id, secrets).for_user(owner);
    log.step(format!("Deploying via {via}")).await;
    let swap = Swap::default();
    // Dropping the deploy future stops further steps and kills the local command or SSH client...
    let result = tokio::select! {
        result = async {
            if let Some(registry) = &registry {
                registry_sign_in(registry, &executor, &mut log).await?;
            }
            let swarm_release = match plan.swarm() {
                Some(_) => Some(execute_swarm(&plan, &executor, auth.as_ref(), &swap, &server_executor, &mut log).await?),
                None => {
                    execute(&plan, &executor, auth.as_ref(), &swap, &server_executor, &mut log).await?;
                    None
                }
            };
            // The service is up either way, so a routing problem is reported without failing it.
            match routing::sync(service, &server_executor).await {
                Ok(notes) => {
                    for note in notes {
                        log.step(note).await;
                    }
                }
                Err(error) => log.step(format!("Domain routing was not updated: {error}")).await,
            }
            let mut kept = match swarm_release {
                Some(kept) => kept,
                None => released(&plan, &executor, &server_executor).await,
            };
            // The checkout is not touched by an image rollback, so its commit is carried over.
            if let (DeployPlan::Release { .. }, Some(source)) = (&plan, &rollback) {
                kept.commit_sha = source.commit_sha.clone();
            }
            Ok::<Released, String>(kept)
        } => Ok(result),
        () = cancelled(deployment_id) => Err(Stopped::Cancelled),
        () = tokio::time::sleep_until(deadline) => Err(Stopped::TimedOut),
    };

    let result = match result {
        Ok(result) => Some(result),
        Err(stopped) => {
            if let Some(swarm) = plan.swarm() {
                match abandon_swarm(&OsCli::new(&executor).docker(), swarm, &swap).await {
                    Ok(Some(done)) => log.step(done).await,
                    Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(deployment_id, %error, "could not undo the Swarm rollout");
                        log.step(format!(
                            "Could not undo the Swarm rollout, check {}: {error}",
                            swarm.service
                        ))
                        .await;
                    }
                }
            } else if let DeployPlan::App { container, .. }
            | DeployPlan::Image { container }
            | DeployPlan::Release { container }
            | DeployPlan::Database { container, .. } = &plan
            {
                match abandon_rollout(&OsCli::new(&executor).docker(), &container.name, &swap).await {
                    Ok(Some(done)) => log.step(done).await,
                    Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(deployment_id, %error, "could not undo the rollout");
                        let name = &container.name;
                        log.step(format!("Could not undo the rollout, check container {name}: {error}"))
                            .await;
                    }
                }
            }
            match stopped {
                Stopped::Cancelled => None,
                Stopped::TimedOut => Some(Err(format!(
                    "Deployment timed out after {}s.",
                    laravel::config().section::<Timeouts>().deploy().as_secs()
                ))),
            }
        }
    };

    Ok(result.map(|result| {
        let (released, error) = match result {
            Ok(released) => (released, None),
            Err(error) => (Released::default(), Some(log.redact(&error))),
        };
        match &error {
            Some(error) => log.output(error),
            None => log.replace_heading("==> Deploying via", "==> Deployed via"),
        }
        Outcome {
            released,
            logs: log.contents(),
            error,
        }
    }))
}

/// The credentials of the registry chosen for the service, which only its owner may use.
async fn registry_login(service: &Service, owner: u64) -> Result<Option<RegistryLogin>, String> {
    let Some(id) = service.registry_id else {
        return Ok(None);
    };
    let registry = Registry::query()
        .filter(Registry::id.eq(id) & Registry::user_id.eq(owner))
        .first()
        .await
        .map_err(|error| format!("Could not load the registry: {error}"))?
        .ok_or("The service's registry no longer exists.")?;

    Ok(Some(RegistryLogin::new(
        &registry.registry_url,
        &registry.username,
        registry.password.as_str(),
    )))
}

#[job(queue = "deploys", timeout = laravel::config().section::<Timeouts>().deploy_job())]
impl DeployService {
    pub async fn handle(self) -> laravel::Result<()> {
        let deployment_id = self.deployment_id;
        let deadline = Instant::now() + laravel::config().section::<Timeouts>().deploy();
        let Some(queued) = Deployment::find(deployment_id).await? else {
            return Ok(());
        };
        let mut service = Service::query().find_or_fail(queued.service_id).await?;
        let env_text = deployment_env(&service).await?;

        let claimed = db::transaction_with_attempts(3, async |_| {
            let Some(mut deployment) = lock_in(deployment_id, &[DeploymentStatus::Queued]).await? else {
                return Ok(false);
            };
            update!(deployment {
                status: DeploymentStatus::Running,
                started_at: Some(laravel::now()),
            })
            .await?;
            let mut service = Service::query().find_or_fail(deployment.service_id).await?;
            update!(service {
                status: ServiceStatus::Building,
            })
            .await?;

            Ok(true)
        })
        .await?;
        if !claimed {
            return Ok(());
        }
        service.status = ServiceStatus::Building;
        if needs_password(&service, &env_text) {
            let password = generate_password();
            update!(service {
                db_password_encrypted: Some(password.as_str()),
            })
            .await?;
        }

        let outcome = deploy(&service, &env_text, deployment_id, queued.rollback_of_id, deadline).await?;
        let Some(Outcome { released, logs, error }) = outcome else {
            return Ok(());
        };

        let (status, final_status, summary) = match error {
            None => (
                DeploymentStatus::Succeeded,
                "succeeded",
                format!("Service {} deployed and running.", service.name),
            ),
            Some(error) => (DeploymentStatus::Failed, "failed", error),
        };
        if !finish(deployment_id, status, &logs).await? {
            return Ok(());
        }
        if status == DeploymentStatus::Succeeded {
            if let Some(runtime) = released.runtime.clone() {
                let mut service = Service::query().find_or_fail(service.id).await?;
                update!(service { runtime: Some(runtime) }).await?;
            }
            keep_swarm_record(&service, deployment_id, &released).await?;
            keep_release(deployment_id, service.kind, released).await?;
        }
        announce(&service, deployment_id, final_status, summary).await;

        Ok(())
    }

    // A job that dies mid-way would otherwise leave an active deployment that blocks every later one...
    pub async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        let progress = Deployment::find(self.deployment_id)
            .await?
            .and_then(|deployment| deployment.logs);
        let detail = failure_detail(error);
        let logs = match progress.as_deref().map(str::trim_end).filter(|s| !s.is_empty()) {
            Some(progress) => format!("{progress}\n{detail}"),
            None => detail.clone(),
        };
        if finish(self.deployment_id, DeploymentStatus::Failed, &logs).await?
            && let Some(deployment) = Deployment::find(self.deployment_id).await?
            && let Some(service) = Service::find(deployment.service_id).await?
        {
            announce(&service, self.deployment_id, "failed", detail).await;
        }

        Ok(())
    }
}

fn failure_detail(error: &laravel::Error) -> String {
    let message = error.to_string();
    if message.contains("has been attempted more than its") {
        format!(
            "Deployment failed: the worker stopped or lost its lease before the previous step finished ({message})."
        )
    } else {
        message
    }
}

async fn announce(service: &Service, deployment_id: u64, status: &str, summary: String) {
    if let Ok(Some(project)) = Project::find(service.project_id).await {
        let _ = DeploymentFinished {
            user_id: project.user_id,
            service_id: service.id,
            service_name: service.name.clone(),
            deployment_id,
            status: status.to_string(),
            summary,
        }
        .dispatch()
        .await;
    }
}

/// What a Swarm rollout ended as, on the deployment and on the service it belongs to.
async fn keep_swarm_record(service: &Service, deployment_id: u64, released: &Released) -> laravel::Result<()> {
    let Some(record) = &released.swarm else {
        return Ok(());
    };
    update!(Deployment::query().filter(Deployment::id.eq(deployment_id)) {
        swarm_service_version: Some(record.service_version as i64),
        swarm_update_state: Some(record.update_state.clone()),
    })
    .await?;
    let mut service = Service::query().find_or_fail(service.id).await?;
    let mut settings = service.swarm().unwrap_or_default();
    if record.pinned_node.is_some() && settings.pinned_node.is_none() {
        settings.pinned_node = record.pinned_node.clone();
        service.swarm_settings = Some(settings.to_json());
    }
    update!(service {
        swarm_last_update_state: Some(record.update_state.clone()),
        swarm_image_digest: record.image_digest.clone(),
        swarm_settings: service.swarm_settings.clone(),
    })
    .await?;
    Ok(())
}

async fn keep_release(deployment_id: u64, kind: ServiceKind, released: Released) -> laravel::Result<()> {
    let rollbackable = released.can_roll_back(kind);
    update!(Deployment::query().filter(Deployment::id.eq(deployment_id)) {
        image_ref: released.image_ref,
        compose_snapshot: released.compose_snapshot,
        commit_sha: released.commit_sha,
        rollbackable: rollbackable,
        updated_at: laravel::now(),
    })
    .await?;

    Ok(())
}

/// Records the outcome unless the deployment was cancelled or removed in the meantime.
async fn finish(deployment_id: u64, status: DeploymentStatus, logs: &str) -> laravel::Result<bool> {
    db::transaction_with_attempts(3, async |_| {
        let Some(mut deployment) = lock_in(deployment_id, &DeploymentStatus::ACTIVE).await? else {
            return Ok(false);
        };
        update!(deployment {
            status: status,
            logs: Some(logs.to_string()),
            finished_at: Some(laravel::now()),
        })
        .await?;

        let mut service = Service::query().find_or_fail(deployment.service_id).await?;
        if status == DeploymentStatus::Succeeded {
            update!(service {
                status: ServiceStatus::Running,
                last_deployed_at: Some(laravel::now()),
            })
            .await?;
        } else {
            update!(service {
                status: ServiceStatus::Failed,
            })
            .await?;
        }

        Ok(true)
    })
    .await
}

pub(crate) async fn deployment_env(service: &Service) -> laravel::Result<String> {
    let environment = Environment::query()
        .filter(Environment::project_id.eq(service.project_id))
        .filter(match service.environment_id {
            Some(id) => Environment::id.eq(id),
            None => Environment::name.eq("production"),
        })
        .first()
        .await?;
    let shared = environment.and_then(|env| env.env_vars_encrypted);

    Ok(merge_env(
        shared.as_ref().map(|vars| vars.as_str()),
        service.env_vars_encrypted.as_ref().map(|vars| vars.as_str()),
    ))
}
