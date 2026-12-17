//! Starting a dashboard update, driving it from the updater process, and finishing the agents.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use laravel::config::database::Source;
use laravel::context::Context;
use os::OsCli;
use os::docker::DockerCli;
use os::docker::core::Mount;
use os::docker::handles::RestartPolicy;
use os::exec::{CommandExecutor, LocalExecutor};
use os::file::FileMode;

use crate::actions::server_leases;
use crate::config::update::Update;
use crate::models::{AgentStatus, Deployment, DeploymentStatus, Server, SshKey, User};
use crate::services::agent::{self, releases};
use crate::services::server_executor::ServerExecutor;
use crate::services::ssh_agent;
use crate::services::swarm_stacks::PANEL_SERVICE;
use crate::services::update::binary::{BinaryHost, Systemd};
use crate::services::update::database::sqlite_path;
use crate::services::update::docker::DockerHost;
use crate::services::update::plan::{Plan, Target};
use crate::services::update::release::{self, Manifest};
use crate::services::update::swarm::{SwarmDatabase, SwarmHost, SwarmHostSettings};
use crate::services::update::{AgentOutcome, AgentState, Phase, Run, Store, current_version, runner, store};

const UPDATER: &str = "openoxide-update";
const DOCKER_SOCKET: &str = "/var/run/docker.sock";
const PANEL_STORAGE: &str = "/app/storage";
const AGENT_RECONNECT: Duration = Duration::from_secs(90);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Docker,
    Binary,
}

pub fn mode() -> Option<Mode> {
    let config = laravel::config().section::<Update>().clone();
    match config.mode.as_deref().map(str::trim) {
        Some("docker") => Some(Mode::Docker),
        Some("binary") => Some(Mode::Binary),
        Some(mode) if !mode.is_empty() => None,
        _ if Path::new("/.dockerenv").exists() => Some(Mode::Docker),
        _ => {
            let unit = format!("/etc/systemd/system/{}.service", config.service);
            (Path::new(&unit).exists() && Path::new("VERSION").is_file()).then_some(Mode::Binary)
        }
    }
}

/// Whether the panel runs as a task of the `openoxide-panel` Swarm stack, which sets this marker.
pub fn swarm_install() -> bool {
    std::env::var("OPENOXIDE_SWARM").is_ok_and(|value| matches!(value.trim(), "1" | "true"))
}

pub fn database_path() -> Result<PathBuf, String> {
    let database = &laravel::config().database;
    match database.connections.get(&database.default).map(|c| &c.source) {
        Some(Source::Url(url)) => sqlite_path(url),
        _ => sqlite_path(""),
    }
}

/// Why this installation cannot update itself from the dashboard.
pub fn unsupported_reason() -> Option<String> {
    if release::public_key().is_none() {
        return Some("No release signing key is configured, so releases cannot be verified.".into());
    }
    if mode().is_none() {
        return Some("Dashboard updates need an install made by install.sh (Docker or binary).".into());
    }
    // A Swarm install is backed up through its database service, whatever the database is.
    if swarm_install() {
        return None;
    }
    database_path().err()
}

/// Verifies the newest release again, records the run and hands it to an updater that outlives the panel.
pub async fn start(user: &User, version: &str) -> laravel::Result<Run> {
    if let Some(reason) = unsupported_reason() {
        return Err(laravel::abort_with(422, reason));
    }
    let latest = release::refresh().await?;
    let (Some(manifest), Some(token), None) = (latest.manifest, latest.token, latest.error.as_ref()) else {
        let reason = latest.error.unwrap_or_else(|| "No release is published yet.".into());
        return Err(laravel::abort_with(422, reason));
    };
    let current = current_version();
    if manifest.version != version {
        return Err(laravel::abort_with(
            409,
            "A different release is available now; review it first.",
        ));
    }
    if let Some(reason) = release::incompatibility(&manifest, &current) {
        return Err(laravel::abort_with(422, reason));
    }
    let busy = Deployment::query()
        .filter(Deployment::status.eq(DeploymentStatus::Running))
        .exists()
        .await?;
    if busy {
        return Err(laravel::abort_with(
            409,
            "Wait for running deployments to finish first.",
        ));
    }

    let mut run = Run::new(&current, &manifest.version, &user.email);
    run.agents = connected_agents().await?;
    let store = store();
    store.begin(&run).map_err(|error| match error {
        crate::services::update::journal::BeginError::AlreadyRunning => {
            laravel::abort_with(409, "An update is already running.")
        }
        crate::services::update::journal::BeginError::Io(error) => error.into(),
    })?;
    run.note("Update requested.");
    store.save(&run)?;

    if let Err(error) = launch(&store, &run, &manifest, token).await {
        run.phase = Phase::Failed;
        run.error = Some(error.clone());
        run.skip_pending_agents();
        run.note("The updater could not be started; the panel was not touched.");
        store.save(&run)?;
        return Err(laravel::abort_with(500, error));
    }
    Ok(run)
}

async fn connected_agents() -> laravel::Result<Vec<AgentOutcome>> {
    Ok(Server::query()
        .filter(Server::agent_status.eq(AgentStatus::Connected))
        .order_by(Server::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|server| AgentOutcome {
            server_id: server.id,
            name: server.name,
            state: AgentState::Pending,
            detail: None,
        })
        .collect())
}

async fn launch(store: &Store, run: &Run, manifest: &Manifest, token: String) -> Result<(), String> {
    let run_dir = store.run_dir(&run.id);
    match mode() {
        Some(Mode::Binary) => launch_unit(&run_dir, run, manifest, token).await,
        Some(Mode::Docker) => launch_container(&run_dir, run, manifest, token).await,
        None => Err("This installation cannot update itself.".into()),
    }
}

/// A copy of the running binary in its own systemd unit, so stopping the panel does not stop it.
async fn launch_unit(run_dir: &Path, run: &Run, manifest: &Manifest, token: String) -> Result<(), String> {
    if !manifest.artifacts.contains_key(std::env::consts::ARCH) {
        return Err(format!("The release has no {} build.", std::env::consts::ARCH));
    }
    let install = std::env::current_dir().map_err(|e| e.to_string())?;
    let port = std::env::var("SERVER_PORT").unwrap_or_else(|_| "8000".into());
    let plan = Plan {
        token,
        target: Target::Binary {
            install: install.clone(),
            database: database_path()?,
            health_url: format!("http://127.0.0.1:{port}/up"),
        },
    };
    plan.write(run_dir).map_err(|e| e.to_string())?;

    let executor = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&executor);
    let updater = run_dir.join("updater");
    let updater = updater.to_string_lossy();
    let running = std::env::current_exe().map_err(|e| e.to_string())?;
    cli.file(running.to_string_lossy().into_owned())
        .copy(updater.as_ref())
        .force(false)
        .preserve(true)
        .execute()
        .await
        .map_err(|e| e.to_string())?;

    cli.file(format!("/etc/systemd/system/{UPDATER}.service"))
        .write_stdin()
        .atomic()
        .mode(FileMode::OwnerReadWriteGroupReadWorldRead)
        .execute(updater_unit(&install, &updater, &run.id))
        .await
        .map_err(|e| format!("Could not install the updater unit: {e}"))?;
    cli.service_api()
        .daemon_reload()
        .run()
        .await
        .map_err(|e| e.to_string())?;
    cli.service(UPDATER)
        .restart()
        .run()
        .await
        .map(drop)
        .map_err(|e| format!("Could not start the updater: {e}"))
}

pub fn updater_unit(install: &Path, updater: &str, run_id: &str) -> String {
    let install = install.display();
    format!(
        "[Unit]\nDescription=OpenOxide updater\nAfter=network-online.target\n\n\
         [Service]\nType=simple\nWorkingDirectory={install}\nEnvironmentFile={install}/.env\n\
         ExecStart={updater} update:run {run_id}\nRestart=on-failure\nRestartSec=5\n"
    )
}

/// The panel has no Docker socket, so it asks the host over SSH for a sibling updater container.
async fn launch_container(run_dir: &Path, run: &Run, manifest: &Manifest, token: String) -> Result<(), String> {
    if manifest.image.is_none() {
        return Err("The release has no panel image.".into());
    }
    let docker = DockerCli::from_executor(host_executor().await?);
    let container = std::env::var("HOSTNAME").map_err(|_| "This container has no hostname".to_string())?;
    let inspect = docker
        .containers()
        .inspect_raw(&container)
        .await
        .map_err(|e| format!("Could not inspect the panel container over SSH: {e}"))?;
    if inspect["Config"]["Labels"]["com.docker.swarm.service.name"] == PANEL_SERVICE {
        return launch_swarm_container(&docker, run_dir, run, &inspect, token).await;
    }
    let panel = PanelContainer::parse(&inspect)?;
    let env_file = format!("{}/.env", panel.compose_dir);
    let plan = Plan {
        token,
        target: Target::Docker {
            compose_files: panel.compose_files.clone(),
            project: panel.project.clone(),
            env_file: env_file.into(),
            database: database_path()?,
            current_image: panel.image.clone(),
        },
    };
    plan.write(run_dir).map_err(|e| e.to_string())?;

    let environment = updater_environment(laravel::config().section::<Update>());
    run_updater_container(&docker, &panel, &run.id, &environment).await
}

/// A Swarm install has no compose project: the sidecar gets the panel's storage and the Docker
/// socket, and rolls the stack's panel service.
async fn launch_swarm_container(
    docker: &DockerCli,
    run_dir: &Path,
    run: &Run,
    inspect: &serde_json::Value,
    token: String,
) -> Result<(), String> {
    let text = |value: &serde_json::Value| value.as_str().filter(|v| !v.is_empty()).map(str::to_string);
    let image = text(&inspect["Image"]).ok_or("The panel container has no image.")?;
    let storage = inspect["Mounts"]
        .as_array()
        .and_then(|mounts| mounts.iter().find(|mount| mount["Destination"] == PANEL_STORAGE))
        .and_then(|mount| text(&mount["Name"]))
        .ok_or("The panel has no storage volume.")?;
    // Postgres installs have no database file; the updater dumps it through the database service.
    let database = database_path().ok();
    let plan = Plan {
        token,
        target: Target::Swarm {
            database,
            current_image: image.clone(),
        },
    };
    plan.write(run_dir).map_err(|e| e.to_string())?;

    let environment = updater_environment(laravel::config().section::<Update>());
    let _ = docker.containers().rm(UPDATER).force().run().await;
    docker
        .containers()
        .create(image.as_str())
        .name(UPDATER)
        .detach()
        .restart(RestartPolicy::OnFailure(5))
        .mount(Mount::bind(DOCKER_SOCKET, DOCKER_SOCKET))
        .mount(Mount::volume(storage.as_str(), PANEL_STORAGE))
        .envs(environment.iter().map(|(name, value)| (*name, value.as_str())))
        .command(["update:run", run.id.as_str()])
        .run()
        .await
        .map(drop)
        .map_err(|e| format!("Could not start the updater container: {e}"))
}

/// What the sidecar needs from the panel's settings. Nothing else is copied: Compose would
/// prefer an exported variable over the project's `.env`.
pub fn updater_environment(update: &Update) -> Vec<(&'static str, String)> {
    let mut environment = vec![("OPENOXIDE_UPDATE_DIR", update.dir.clone())];
    if let Some(key) = update.public_key.as_ref().filter(|key| !key.trim().is_empty()) {
        environment.push(("OPENOXIDE_UPDATE_PUBLIC_KEY", key.clone()));
    }
    environment
}

/// The panel's own image beside the Docker socket, its storage and the Compose project.
pub async fn run_updater_container(
    docker: &DockerCli,
    panel: &PanelContainer,
    run_id: &str,
    environment: &[(&str, String)],
) -> Result<(), String> {
    // Only the previous run's finished container can be left under this name.
    let _ = docker.containers().rm(UPDATER).force().run().await;
    docker
        .containers()
        .create(panel.image.as_str())
        .name(UPDATER)
        .detach()
        .restart(RestartPolicy::OnFailure(5))
        .mount(Mount::bind(DOCKER_SOCKET, DOCKER_SOCKET))
        .mount(Mount::volume(panel.storage.as_str(), PANEL_STORAGE))
        .mount(Mount::bind(&panel.compose_dir, panel.compose_dir.clone()))
        .envs(environment.iter().map(|(name, value)| (*name, value.as_str())))
        .command(["update:run", run_id])
        .run()
        .await
        .map(drop)
        .map_err(|e| format!("Could not start the updater container: {e}"))
}

async fn host_executor() -> Result<CommandExecutor, String> {
    let host = Server::query()
        .filter(Server::is_local.eq(Some(true)))
        .order_by(Server::user_id.asc())
        .first()
        .await
        .map_err(|e| e.to_string())?
        .ok_or("Updating a Docker install needs the local Host over SSH; re-run install.sh to set it up.")?;
    ServerExecutor::new(&host)?.ssh_command_executor().await
}

/// What Compose recorded about the panel's own container.
pub struct PanelContainer {
    pub image: String,
    pub storage: String,
    pub project: String,
    pub compose_dir: String,
    pub compose_files: Vec<String>,
}

impl PanelContainer {
    pub fn parse(inspect: &serde_json::Value) -> Result<Self, String> {
        let text = |value: &serde_json::Value| value.as_str().filter(|v| !v.is_empty()).map(str::to_string);
        let label = |name: &str| {
            text(&inspect["Config"]["Labels"][format!("com.docker.compose.{name}")])
                .ok_or_else(|| format!("The panel was not started by Docker Compose (no {name} label)."))
        };
        let storage = inspect["Mounts"]
            .as_array()
            .and_then(|mounts| mounts.iter().find(|mount| mount["Destination"] == PANEL_STORAGE))
            .and_then(|mount| text(&mount["Name"]))
            .ok_or("The panel has no storage volume.")?;

        Ok(Self {
            image: text(&inspect["Image"]).ok_or("The panel container has no image.")?,
            storage,
            project: label("project")?,
            compose_dir: label("project.working_dir")?,
            compose_files: label("project.config_files")?.split(',').map(str::to_string).collect(),
        })
    }
}

/// The updater process: rebuilds the host from the plan and runs the state machine to the end.
pub async fn drive(run_id: &str) -> laravel::Result<()> {
    let store = store();
    let Some(_lock) = store.lock_updater(run_id)? else {
        return Ok(());
    };
    let Some(mut run) = store.current().filter(|run| run.id == run_id) else {
        return Ok(());
    };
    store.beat(run_id)?;
    let heartbeat = {
        let (store, id) = (store.clone(), run.id.clone());
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(10)).await;
                let _ = store.beat(&id);
            }
        })
    };

    let outcome = drive_host(&store, &mut run).await;
    heartbeat.abort();
    match outcome {
        // A journal that cannot be written leaves the run resumable: exit nonzero and be restarted.
        Ok(journal) => journal?,
        Err(error) => {
            run.phase = Phase::Failed;
            run.error = Some(error);
            run.skip_pending_agents();
            run.note("The updater could not use its plan.");
            store.save(&run)?;
        }
    }
    Ok(())
}

async fn drive_host(store: &Store, run: &mut Run) -> Result<std::io::Result<()>, String> {
    let run_dir = store.run_dir(&run.id);
    let plan = Plan::read(&run_dir)?;
    let key = release::public_key().ok_or("No release signing key is configured.")?;
    let manifest = release::verify(&plan.token, &key)?;
    if manifest.version != run.to_version {
        return Err("The plan does not match the requested release.".into());
    }

    Ok(match plan.target {
        Target::Binary {
            install,
            database,
            health_url,
        } => {
            let arch = std::env::consts::ARCH.to_string();
            let artifact = manifest
                .artifacts
                .get(&arch)
                .cloned()
                .ok_or_else(|| format!("The release has no {arch} build."))?;
            let host = BinaryHost {
                store: store.clone(),
                run_dir,
                database,
                artifact,
                arch,
                version: run.to_version.clone(),
                health_url,
                health_timeout: Duration::from_secs(120),
                service: Systemd {
                    unit: laravel::config().section::<Update>().service.clone(),
                    install: install.clone(),
                },
                install,
            };
            runner::run(store, &host, run).await
        }
        Target::Docker {
            compose_files,
            project,
            env_file,
            database,
            current_image,
        } => {
            let host = DockerHost {
                docker: DockerCli::new_local(),
                store: store.clone(),
                run_dir,
                compose_files,
                project,
                env_file,
                database,
                image: manifest.image.ok_or("The release has no panel image.")?,
                current_image,
                from_version: run.from_version.clone(),
                to_version: run.to_version.clone(),
                health_timeout: Duration::from_secs(180),
            };
            runner::run(store, &host, run).await
        }
        Target::Swarm {
            database,
            current_image,
        } => {
            let host = SwarmHost::new(SwarmHostSettings {
                docker: DockerCli::new_local(),
                store: store.clone(),
                run_dir,
                database: database.map_or(SwarmDatabase::Postgres, SwarmDatabase::Sqlite),
                image: manifest.image.ok_or("The release has no panel image.")?,
                current_image,
                from_version: run.from_version.clone(),
                to_version: run.to_version.clone(),
                health_timeout: Duration::from_secs(300),
            });
            runner::run(store, &host, run).await
        }
    })
}

static FINISHING: AtomicBool = AtomicBool::new(false);

/// Server-process tick: once the new panel is committed, updates the hosts that were connected.
pub async fn finish_agents() -> laravel::Result<()> {
    let store = store();
    let pending = store
        .current()
        .is_some_and(|run| run.phase == Phase::Agents && run.to_version == current_version() && !store.is_held());
    if !pending || FINISHING.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let context = Context::current().expect("ticks run inside the application");
    let root = std::env::current_dir()?;
    tokio::spawn(context.scope(async move {
        if let Err(error) = update_agents(&store, &root).await {
            tracing::warn!(%error, "Could not finish updating the agents");
        }
        FINISHING.store(false, Ordering::SeqCst);
    }));
    Ok(())
}

/// `root` is the installation whose staged agent builds came with this release.
pub async fn update_agents(store: &Store, root: &Path) -> laravel::Result<()> {
    let Some(mut run) = store.current().filter(|run| run.phase == Phase::Agents) else {
        return Ok(());
    };

    for index in 0..run.agents.len() {
        if !matches!(run.agents[index].state, AgentState::Pending | AgentState::Updating) {
            continue;
        }
        run.agents[index].state = AgentState::Updating;
        run.note(format!("Updating the agent on {}.", run.agents[index].name));
        store.save(&run)?;

        let (state, detail) = update_agent(run.agents[index].server_id, root)
            .await
            .unwrap_or_else(|error| (AgentState::Failed, Some(error.to_string())));
        run.agents[index].state = state;
        run.agents[index].detail = detail;
        store.save(&run)?;
    }

    let failed = run.agents.iter().filter(|a| a.state == AgentState::Failed).count();
    run.phase = Phase::Completed;
    run.note(if failed == 0 {
        "Update complete.".to_string()
    } else {
        format!("Update complete; {failed} agent(s) failed and kept their previous version.")
    });
    store.save(&run)?;
    Ok(())
}

async fn update_agent(server_id: u64, root: &Path) -> laravel::Result<(AgentState, Option<String>)> {
    let skipped = |reason: &str| Ok((AgentState::Skipped, Some(reason.to_string())));
    if !agent::wait_until_connected(server_id, AGENT_RECONNECT).await {
        return skipped("The host did not reconnect to the new panel.");
    }
    let server = Server::query().find_or_fail(server_id).await?;
    let Some(arch) = server.agent_arch.clone() else {
        return skipped("The host never reported its architecture.");
    };
    if releases::find_staged_host(root, &arch).is_none() {
        return skipped(&format!("This release ships no {arch} agent."));
    }
    releases::publish_staged(root, &arch).await?;
    let Some(release) = releases::latest_for(&arch).await? else {
        return skipped(&format!("No {arch} agent is published."));
    };
    if releases::runs_release(server.agent_version.as_deref(), &release) {
        return Ok((AgentState::Current, server.agent_version.clone()));
    }
    if server.agent_held_version.as_deref() == Some(release.version.as_str()) {
        return skipped("This build was rolled back on the host and is held.");
    }
    let Some(key_id) = server.ssh_key_id else {
        return skipped("No SSH key is attached to install it with.");
    };
    let key = SshKey::query().find_or_fail(key_id).await?;

    let install = async {
        let session = ssh_agent::connect(&server, &key).await?;
        ssh_agent::install(&session, &server, None).await
    };
    Ok(match server_leases::holding(server.id, 900, install).await? {
        Some(Ok(installed)) => (AgentState::Updated, Some(installed.version)),
        Some(Err(error)) => (AgentState::Failed, Some(error)),
        None => (
            AgentState::Failed,
            Some("Another operation was running on the host.".into()),
        ),
    })
}
