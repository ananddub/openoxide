use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

use os::OsCli;
use os::docker::DockerCli;
use os::docker::core::{Mount, Port};
use os::docker::handles::RestartPolicy;
use os::docker::query::filter::ContainerFilter;
use os::exec::ExecError;
use os::git::types::GitAuth;
use tokio_util::sync::CancellationToken;

use super::plan::ContainerPlan;
use super::stream::follow_until_idle;
use crate::config::timeouts::Timeouts;
use crate::jobs::deploy_log::DeployLog;

/// A server that stops sending mid-clone fails the deployment after this long, not at its 30 minute deadline.
const FETCH_IDLE_LIMIT: Duration = Duration::from_secs(180);
const READY_POLL: Duration = Duration::from_secs(2);
const READY_ATTEMPTS: u32 = 90;
/// Consecutive good polls before a container without a `HEALTHCHECK` counts as up.
const STABLE_POLLS: u32 = 3;
pub(super) const STARTUP_LOG_LINES: usize = 30;
const FAILURE_LOG_LINES: usize = 100;
const INSPECT_FORMAT: &str = "{{.State.Status}}|{{.RestartCount}}|{{if .State.Health}}{{.State.Health.Status}}{{end}}";

#[derive(Debug, PartialEq, Eq)]
pub enum Readiness {
    Healthy,
    /// Up, but with no health check to confirm it.
    Running,
    Starting,
    Failed(String),
}

/// Reads one `docker inspect` line in [`INSPECT_FORMAT`].
pub fn readiness(inspect: &str) -> Readiness {
    let mut fields = inspect.trim().split('|');
    let status = fields.next().unwrap_or_default();
    let restarts: u32 = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let health = fields.next().unwrap_or_default();

    if matches!(status, "exited" | "dead" | "restarting") || restarts > 0 || health == "unhealthy" {
        return Readiness::Failed(format!("status {status}, {restarts} restarts, health {health:?}"));
    }
    match (status, health) {
        ("running", "healthy") => Readiness::Healthy,
        ("running", "") => Readiness::Running,
        _ => Readiness::Starting,
    }
}

pub(super) async fn sync_repository(
    cli: &OsCli<'_>,
    dir: &str,
    repo_url: &str,
    branch: &str,
    submodules: bool,
    auth: Option<&GitAuth>,
    log: &mut DeployLog,
) -> Result<(), String> {
    let git = cli.git();
    let cancel = CancellationToken::new();
    let has_clone = match cli.dir_api().dir(format!("{dir}/.git")).exists().run().await {
        Ok(_) => true,
        Err(ExecError::CommandFailed { code: Some(1), .. }) => false,
        Err(error) => return Err(format!("Could not inspect {dir}: {error}")),
    };

    if !has_clone {
        let mut clone = git.clone(repo_url).branch(branch).destination(dir).progress();
        if let Some(auth) = auth {
            clone = clone.auth(auth.clone());
        }
        Box::pin(follow_until_idle(log, FETCH_IDLE_LIMIT, |sender| {
            clone.stream_cancelled(sender, &cancel)
        }))
        .await
        .map_err(|e| format!("git clone failed: {e}"))?;
        return update_submodules(&git, dir, submodules, auth, log).await;
    }

    // Fetching by URL follows a changed remote, and a forced checkout follows a force-push.
    let repository = Clone::clone(&git).with_repository(dir);
    let mut fetch = repository
        .fetch()
        .end_of_options()
        .remote(repo_url)
        .refspec(branch)
        .progress();
    if let Some(auth) = auth {
        fetch = fetch.auth(auth.clone());
    }
    Box::pin(follow_until_idle(log, FETCH_IDLE_LIMIT, |sender| {
        fetch.stream_cancelled(sender, &cancel)
    }))
    .await
    .map_err(|e| format!("git fetch failed: {e}"))?;
    let out = repository
        .checkout()
        .force()
        .create_or_reset(branch)
        .start_point("FETCH_HEAD")
        .run()
        .await
        .map_err(|e| format!("git checkout failed: {e}"))?;

    log.output(&out.stdout);
    log.output(&out.stderr);
    update_submodules(&git, dir, submodules, auth, log).await
}

/// A checkout leaves submodule directories empty (or at an old commit) until they are updated.
async fn update_submodules(
    git: &os::git::GitCli,
    dir: &str,
    enabled: bool,
    auth: Option<&GitAuth>,
    log: &mut DeployLog,
) -> Result<(), String> {
    if !enabled {
        return Ok(());
    }
    let repository = Clone::clone(git).with_repository(dir);
    let mut update = repository.submodule().update().init().recursive();
    if let Some(auth) = auth {
        update = update.auth(auth.clone());
    }
    let out = update
        .run()
        .await
        .map_err(|e| format!("git submodule update failed: {e}"))?;
    log.output(&out.stdout);
    log.output(&out.stderr);
    Ok(())
}

async fn container_exists(docker: &DockerCli, name: &str) -> Result<bool, String> {
    let out = docker
        .containers()
        .ps()
        .all()
        .filter(ContainerFilter::name(format!("^/{name}$")))
        .format("{{.Names}}")
        .run()
        .await
        .map_err(|e| format!("docker ps failed: {e}"))?;
    Ok(out.stdout.lines().any(|line| line.trim() == name))
}

fn previous_name(name: &str) -> String {
    format!("{name}-previous")
}

/// What a rollout in progress has changed on the host, so an abandoned one can be undone.
#[derive(Default)]
pub(crate) struct Swap(AtomicU8);

impl Swap {
    const IDLE: u8 = 0;
    const REPLACING: u8 = 1;
    const FIRST: u8 = 2;
    /// A Swarm service is being updated; cancelling rolls it back.
    pub(crate) const SWARM_UPDATING: u8 = 3;
    /// A Swarm stack is being created for the first time; cancelling removes it.
    pub(crate) const SWARM_FIRST: u8 = 4;

    fn set(&self, stage: u8) {
        self.0.store(stage, Ordering::SeqCst);
    }

    pub(crate) fn mark(&self, stage: u8) {
        self.set(stage);
    }

    pub(crate) fn stage(&self) -> u8 {
        self.0.load(Ordering::SeqCst)
    }
}

/// Puts back the container an unfinished rollout set aside; `false` when there is none.
async fn restore_previous(docker: &DockerCli, name: &str) -> Result<bool, String> {
    bounded(async {
        let previous = previous_name(name);
        if !container_exists(docker, &previous).await? {
            return Ok(false);
        }
        // There may be no candidate to remove.
        let _ = docker.container(name).remove().force().run().await;
        docker
            .containers()
            .rename(&previous, name)
            .run()
            .await
            .map_err(|e| format!("restoring the previous container failed: {e}"))?;
        start_previous(docker, name).await?;
        Ok(true)
    })
    .await
}

async fn start_previous(docker: &DockerCli, name: &str) -> Result<(), String> {
    docker
        .container(name)
        .start()
        .run()
        .await
        .map_err(|e| format!("restarting the previous container failed: {e}"))?;
    Ok(())
}

async fn bounded<T>(work: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    let limit = laravel::config().section::<Timeouts>().restore();
    tokio::time::timeout(limit, work)
        .await
        .unwrap_or_else(|_| Err(format!("restoring timed out after {}s", limit.as_secs())))
}

/// Undoes a rollout that was cancelled or ran out of time, and says what it did.
pub(crate) async fn abandon_rollout(
    docker: &DockerCli,
    name: &str,
    swap: &Swap,
) -> Result<Option<&'static str>, String> {
    match swap.0.load(Ordering::SeqCst) {
        Swap::REPLACING => {
            if !restore_previous(docker, name).await? {
                // Stopped or renamed back already, but maybe not started yet...
                bounded(start_previous(docker, name)).await?;
            }
            Ok(Some("Restored the previous container"))
        }
        Swap::FIRST => {
            bounded(async {
                if !container_exists(docker, name).await? {
                    return Ok(None);
                }
                docker
                    .container(name)
                    .remove()
                    .force()
                    .run()
                    .await
                    .map_err(|e| format!("removing the new container failed: {e}"))?;
                Ok(Some("Removed the new container"))
            })
            .await
        }
        _ => Ok(None),
    }
}

/// [`abandon_rollout`] for a plan running on Swarm.
pub(crate) async fn abandon_swarm(
    docker: &DockerCli,
    plan: &super::plan::SwarmPlan,
    swap: &Swap,
) -> Result<Option<&'static str>, String> {
    super::swarm::rollout::abandon(docker, &plan.stack, &plan.service, swap).await
}

async fn wait_until_ready(docker: &DockerCli, name: &str, log: &mut DeployLog) -> Result<(), String> {
    let mut stable = 0;
    let mut reported = None;
    for attempt in 0..READY_ATTEMPTS {
        let out = docker
            .containers()
            .inspect_cmd(name)
            .format(INSPECT_FORMAT)
            .run()
            .await
            .map_err(|e| format!("docker inspect failed: {e}"))?;
        let state = readiness(&out.stdout);
        let progress = match &state {
            Readiness::Healthy => "Health check passed",
            Readiness::Running => "Container is running, no health check; confirming it stays up",
            Readiness::Starting => "Container is starting, waiting for its health check",
            Readiness::Failed(_) => "Container stopped or became unhealthy",
        };
        if reported != Some(progress) {
            log.step(format!("{progress} ({}s)", u64::from(attempt) * READY_POLL.as_secs()))
                .await;
            reported = Some(progress);
        }
        match state {
            Readiness::Healthy => return Ok(()),
            Readiness::Running => stable += 1,
            Readiness::Starting => stable = 0,
            Readiness::Failed(reason) => return Err(format!("Container failed to start: {reason}")),
        }
        if stable >= STABLE_POLLS {
            return Ok(());
        }
        tokio::time::sleep(READY_POLL).await;
    }
    Err("Container did not become ready in time.".to_string())
}

/// The container is removed after a failed rollout, so its output has to be read first.
async fn append_container_logs(docker: &DockerCli, name: &str, lines: usize, log: &mut DeployLog) {
    match docker.container(name).logs().tail(lines).output().await {
        Ok(output) => {
            log.step(format!("Container logs (last {lines} lines)")).await;
            log.output(&output);
        }
        Err(error) => log.step(format!("Could not read container logs: {error}")).await,
    }
}

async fn start_candidate(docker: &DockerCli, plan: &ContainerPlan, log: &mut DeployLog) -> Result<(), String> {
    let mut publish = Port::tcp(plan.publish.host, plan.publish.container);
    if let Some(ip) = plan.publish.host_ip {
        publish = publish.host_ip(ip);
    }
    let containers = docker.containers();
    let mut create = containers
        .create(&plan.image)
        .name(&plan.name)
        .detach()
        .restart(plan.options.restart.clone().unwrap_or(RestartPolicy::UnlessStopped))
        .label("openoxide.service_id", plan.service_id.to_string())
        .envs(plan.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
        .publish(publish);
    if let Some(network) = plan.network {
        create = create.network(network);
    }
    if let Some((source, target)) = &plan.mount {
        create = create.mount(Mount::bind(source, target));
    }
    if let Some(memory) = plan.memory {
        create = create.memory(memory);
    }
    if let Some(cpus) = plan.cpus {
        create = create.cpus(cpus);
    }
    let options = &plan.options;
    for port in &options.ports {
        create = create.publish(port.clone());
    }
    for mount in &options.mounts {
        create = create.mount(mount.clone());
    }
    for (name, value) in &options.labels {
        create = create.label(name, value);
    }
    if let Some(seconds) = options.stop_timeout {
        create = create.stop_timeout(seconds);
    }
    if let Some(driver) = &options.log_driver {
        create = create.log_driver(driver);
    }
    if let Some(check) = &options.healthcheck {
        create = create
            .health_cmd(&check.command)
            .health_interval(check.interval)
            .health_timeout(check.timeout)
            .health_retries(check.retries);
    }
    if let Some(memory) = options.memory_reservation {
        create = create.memory_reservation(memory);
    }
    if let Some(entrypoint) = plan.entrypoint {
        create = create.entrypoint([entrypoint]);
    }
    if !plan.command.is_empty() {
        create = create.command(plan.command.clone());
    }
    log.step(format!(
        "Starting container {} from {} with {} environment variables",
        plan.name,
        plan.image,
        plan.env.len()
    ))
    .await;
    let out = create
        .run()
        .await
        .map_err(|error| run_error(&error.to_string(), plan.publish.host))?;
    log.output(&out.stderr);
    let id: String = out.stdout.trim().chars().take(12).collect();
    if !id.is_empty() {
        log.output(&format!("Container ID: {id}"));
    }

    for network in &plan.options.networks {
        docker
            .networks()
            .connect(network, &plan.name)
            .run()
            .await
            .map_err(|e| format!("joining network {network} failed: {e}"))?;
    }

    let ready = wait_until_ready(docker, &plan.name, log).await;
    let lines = if ready.is_ok() {
        STARTUP_LOG_LINES
    } else {
        FAILURE_LOG_LINES
    };
    append_container_logs(docker, &plan.name, lines, log).await;
    ready
}

fn run_error(error: &str, port: u16) -> String {
    let taken = error.contains("port is already allocated") || error.contains("address already in use");
    match taken {
        true => format!(
            "A host port is already in use on this server. Change the service's port (currently {port}) or its \
             external port, then deploy again.\ndocker run failed: {error}"
        ),
        false => format!("docker run failed: {error}"),
    }
}

/// Swaps the running container for the planned one, keeping the old one until the new one is ready.
/// `swap` records how far it got, for [`abandon_rollout`].
pub(super) async fn roll_out(
    docker: &DockerCli,
    plan: &ContainerPlan,
    swap: &Swap,
    log: &mut DeployLog,
) -> Result<(), String> {
    let name = &plan.name;
    let previous = previous_name(name);
    restore_previous(docker, name).await?;
    let replacing = container_exists(docker, name).await?;

    swap.set(if replacing { Swap::REPLACING } else { Swap::FIRST });
    let result = async {
        if replacing {
            log.step(format!(
                "Stopping the current container {name} (kept until the new one is up)"
            ))
            .await;
            docker
                .containers()
                .rename(name, &previous)
                .run()
                .await
                .map_err(|e| format!("docker rename failed: {e}"))?;
            docker
                .container(&previous)
                .stop()
                .run()
                .await
                .map_err(|e| format!("docker stop failed: {e}"))?;
        }
        start_candidate(docker, plan, log).await
    }
    .await;

    match &result {
        Ok(_) if replacing => {
            // A leftover is cleared by the next rollout.
            let _ = docker.container(&previous).remove().force().run().await;
        }
        Ok(_) => {}
        Err(error) if replacing => {
            log.step("Restoring the previous container").await;
            restore_previous(docker, name)
                .await
                .map_err(|restore| format!("{error}\n{restore}"))?;
        }
        Err(_) => {
            let _ = docker.container(name).remove().force().run().await;
        }
    }
    swap.set(Swap::IDLE);

    result
}
