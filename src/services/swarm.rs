//! Docker Swarm on a managed server: cluster status, bootstrap and node management.
//!
//! Every operation goes through the typed `os` docker builders over the server's transport, so a
//! host reached by gRPC or SSH behaves the same. A server that is not in a Swarm stays a plain
//! standalone Docker host; nothing here is required for it to deploy.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::time::Duration;

use laravel::model::update;
use os::OsCli;
use os::docker::core::types::{NodeAvailability, NodeRole, SwarmRole};
use os::docker::{DockerCli, NetworkDriver};
use os::exec::ExecError;
use serde::Serialize;

use crate::models::Server;
use crate::services::agent::types::{SWARM_INTERNAL_NETWORK, SWARM_NETWORK};
use crate::services::server_executor::ServerExecutor;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const MANAGER_PORT: u16 = 2377;
/// Swarm's `ControlAvailable` needs Docker 20.10 for the node labels and overlay options used here.
const MIN_DOCKER_MAJOR: u32 = 20;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SwarmStatus {
    /// `active`, `inactive`, `pending`, `error` or `locked`, as the daemon reports it.
    pub state: String,
    pub active: bool,
    /// Whether this node can run cluster commands, that is, it is a manager.
    pub manager: bool,
    pub node_id: Option<String>,
    pub node_addr: Option<String>,
    pub nodes: u32,
    pub managers: u32,
    pub cluster_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SwarmNode {
    pub id: String,
    pub hostname: String,
    pub role: String,
    pub availability: String,
    pub status: String,
    pub addr: String,
    pub leader: bool,
    pub reachability: Option<String>,
    pub engine_version: String,
    pub labels: BTreeMap<String, String>,
    /// Whether this is the node the panel is talking to.
    pub current: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct JoinCommands {
    pub worker_token: String,
    pub manager_token: String,
    pub worker_command: String,
    pub manager_command: String,
}

pub fn docker(server: &Server) -> Result<DockerCli, String> {
    Ok(ServerExecutor::new(server)?.docker(COMMAND_TIMEOUT))
}

pub async fn status(docker: &DockerCli) -> Result<SwarmStatus, String> {
    let info = docker.swarm().inspect().await.map_err(|e| e.to_string())?;
    let state = if info.local_node_state.is_empty() {
        "inactive".to_string()
    } else {
        info.local_node_state.clone()
    };
    let non_empty = |value: &str| (!value.is_empty()).then(|| value.to_string());

    Ok(SwarmStatus {
        active: state == "active",
        manager: info.control_available,
        node_id: non_empty(&info.node_id),
        node_addr: non_empty(&info.node_addr),
        nodes: info.nodes,
        managers: info.managers,
        cluster_id: info.cluster.as_ref().and_then(|cluster| non_empty(&cluster.id)),
        error: non_empty(&info.error),
        state,
    })
}

/// The address other nodes should reach this one on: a literal IP in the server's host, else its
/// stored public IP. `None` lets Docker pick, which only fails on hosts with several addresses.
pub fn advertise_addr(host: &str, public_ip: Option<&str>) -> Option<String> {
    let usable = |value: &str| {
        value
            .trim()
            .parse::<IpAddr>()
            .ok()
            .filter(|ip| !ip.is_loopback() && !ip.is_unspecified())
            .map(|ip| ip.to_string())
    };
    usable(host).or_else(|| public_ip.and_then(usable))
}

pub async fn init(docker: &DockerCli, advertise: Option<&str>) -> Result<(), String> {
    let mut init = docker.swarm().init().listen_addr(format!("0.0.0.0:{MANAGER_PORT}"));
    if let Some(addr) = advertise {
        init = init.advertise_addr(addr);
    }
    init.run().await.map(drop).map_err(|e| failure(&e))
}

pub async fn leave(docker: &DockerCli, force: bool) -> Result<(), String> {
    let leave = docker.swarm().leave();
    let leave = if force { leave.force() } else { leave };
    leave.run().await.map(drop).map_err(|e| failure(&e))
}

/// Creates the two overlay networks Swarm workloads use, or verifies the ones that exist: a network
/// of that name that is not a Swarm-scoped overlay is an error, never replaced. The legacy
/// `openoxide` bridge is not touched. Outside a manager nothing changes. Resolves to what was created.
pub async fn ensure_overlay_networks(docker: &DockerCli) -> Result<Vec<&'static str>, String> {
    if !status(docker).await?.manager {
        return Ok(Vec::new());
    }
    let mut created = Vec::new();
    for (name, attachable) in [(SWARM_NETWORK, true), (SWARM_INTERNAL_NETWORK, false)] {
        if ensure_overlay(docker, name, attachable).await? {
            created.push(name);
        }
    }
    Ok(created)
}

async fn ensure_overlay(docker: &DockerCli, name: &str, attachable: bool) -> Result<bool, String> {
    let networks = docker.networks();
    match networks.inspect(name).await {
        Ok(existing) => return verify_overlay(name, &existing.driver, &existing.scope).map(|()| false),
        Err(ExecError::CommandFailed { .. }) => {}
        Err(error) => return Err(failure(&error)),
    }
    let create = networks.create(name).driver(NetworkDriver::Overlay);
    let create = if attachable {
        create.attachable()
    } else {
        create.opt("encrypted", "true")
    };
    match create.run().await {
        Ok(_) => Ok(true),
        // A concurrent setup created it between the inspect and the create.
        Err(ExecError::CommandFailed { stderr, .. }) if stderr.contains("already exists") => Ok(false),
        Err(error) => Err(failure(&error)),
    }
}

pub fn verify_overlay(name: &str, driver: &str, scope: &str) -> Result<(), String> {
    if driver == "overlay" && scope == "swarm" {
        return Ok(());
    }
    Err(format!(
        "Network {name} already exists as a {scope} {driver} network, not a Swarm overlay. Remove or rename it, then try again."
    ))
}

/// Server setup: starts a one-node Swarm when the host is not in one and makes sure the shared
/// network exists. Returns a one-line summary for the setup log.
pub async fn ensure_cluster(server: &Server) -> Result<String, String> {
    let docker = docker(server)?;
    let current = status(&docker).await?;
    let mut notes = Vec::new();
    if !current.active {
        init(
            &docker,
            advertise_addr(&server.host, server.public_ip.as_deref()).as_deref(),
        )
        .await?;
        notes.push("Swarm initialized");
    } else if !current.manager {
        return Ok("Swarm joined as a worker; cluster setup is left to its managers".to_string());
    } else {
        notes.push("Swarm already active");
    }
    if !ensure_overlay_networks(&docker).await?.is_empty() {
        notes.push("overlay networks created");
    }

    let mut synced = server.clone();
    sync(&mut synced).await.ok();

    Ok(notes.join(", "))
}

/// The panel server registered for the Swarm node named `hostname`, among `owner`'s servers.
pub async fn node_server(docker: &DockerCli, owner: u64, hostname: &str) -> Result<Option<Server>, String> {
    let nodes = nodes(docker, None).await?;
    let Some(node) = nodes.iter().find(|node| node.hostname == hostname) else {
        return Ok(None);
    };
    Server::query()
        .filter(Server::user_id.eq(owner) & Server::swarm_node_id.eq(node.id.as_str()))
        .first()
        .await
        .map_err(|error| error.to_string())
}

/// The hostname of one node, which placement constraints name; `None` when it cannot be read.
pub async fn node_hostname(docker: &DockerCli, node_id: Option<&str>) -> Option<String> {
    let id = node_id?;
    let inspected = docker.nodes().inspect_all(&[id.to_owned()]).await.ok()?;
    inspected
        .into_iter()
        .next()
        .map(|node| node.description.hostname)
        .filter(|hostname| !hostname.is_empty())
}

pub async fn nodes(docker: &DockerCli, current_id: Option<&str>) -> Result<Vec<SwarmNode>, String> {
    let listed = docker.nodes().list().run_json().await.map_err(|e| failure(&e))?;
    let ids: Vec<String> = listed.into_iter().map(|node| node.id).collect();
    let inspected = docker.nodes().inspect_all(&ids).await.map_err(|e| failure(&e))?;

    let mut nodes: Vec<SwarmNode> = inspected
        .into_iter()
        .map(|node| {
            let manager = node.manager_status.as_ref();
            SwarmNode {
                current: current_id == Some(node.id.as_str()),
                role: node.spec.role.to_string(),
                availability: node.spec.availability,
                status: node.status.state,
                addr: node.status.addr,
                leader: manager.is_some_and(|m| m.leader),
                reachability: manager.map(|m| m.reachability.clone()).filter(|r| !r.is_empty()),
                engine_version: node.description.engine.engine_version,
                hostname: node.description.hostname,
                labels: node.spec.labels.into_iter().collect(),
                id: node.id,
            }
        })
        .collect();
    nodes.sort_by(|a, b| (a.role != "manager", &a.hostname).cmp(&(b.role != "manager", &b.hostname)));

    Ok(nodes)
}

pub async fn join_commands(docker: &DockerCli, server: &Server) -> Result<JoinCommands, String> {
    let info = status(docker).await?;
    if !info.manager {
        return Err("Join tokens can only be read from a Swarm manager.".to_string());
    }
    let tokens = docker.swarm().join_token();
    let worker_token = tokens.get(SwarmRole::Worker).await.map_err(|e| failure(&e))?;
    let manager_token = tokens.get(SwarmRole::Manager).await.map_err(|e| failure(&e))?;
    let host = info
        .node_addr
        .clone()
        .or_else(|| advertise_addr(&server.host, server.public_ip.as_deref()))
        .unwrap_or_else(|| server.host.clone());
    let target = join_target(&host);

    Ok(JoinCommands {
        worker_command: join_command(&worker_token, &target),
        manager_command: join_command(&manager_token, &target),
        worker_token,
        manager_token,
    })
}

pub async fn rotate_token(docker: &DockerCli, role: SwarmRole) -> Result<(), String> {
    docker
        .swarm()
        .join_token()
        .rotate(role)
        .await
        .map(drop)
        .map_err(|e| failure(&e))
}

/// A change to one node. Labels are applied with the role and availability in one `node update`.
#[derive(Debug, Default)]
pub struct NodeChange {
    pub role: Option<NodeRole>,
    pub availability: Option<NodeAvailability>,
    pub add_labels: Vec<(String, String)>,
    pub remove_labels: Vec<String>,
}

pub async fn update_node(docker: &DockerCli, node_id: &str, change: NodeChange) -> Result<(), String> {
    let mut update = docker.nodes().update(node_id);
    if let Some(role) = change.role {
        update = update.role(role);
    }
    if let Some(availability) = change.availability {
        update = update.availability(availability);
    }
    for (key, value) in &change.add_labels {
        update = update.label(key, value);
    }
    for key in &change.remove_labels {
        update = update.remove_label(key);
    }
    update.run().await.map(drop).map_err(|e| failure(&e))
}

pub async fn remove_node(docker: &DockerCli, node_id: &str, force: bool) -> Result<(), String> {
    let remove = docker.nodes().remove(node_id);
    let remove = if force { remove.force() } else { remove };
    remove.run().await.map(drop).map_err(|e| failure(&e))
}

pub fn join_target(host: &str) -> String {
    // `node_addr` is a bare address; IPv6 needs brackets before the port.
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{MANAGER_PORT}")
    } else {
        format!("{host}:{MANAGER_PORT}")
    }
}

pub fn join_command(token: &str, target: &str) -> String {
    format!("docker swarm join --token {token} {target}")
}

fn failure(error: &ExecError) -> String {
    match error {
        ExecError::CommandFailed { stderr, .. } if !stderr.trim().is_empty() => stderr.trim().to_string(),
        other => other.to_string(),
    }
}

/// The docker client of the server that runs cluster commands for `server`, with that server. A
/// worker's commands go to its manager, so nothing here ever reaches `stack deploy` on a worker.
pub async fn control(server: &Server) -> Result<(Server, DockerCli), String> {
    let control = server.control_server().await?;
    let docker = docker(&control)?;
    Ok((control, docker))
}

/// What a join would need that cannot be fixed afterwards: a manager that answers, a daemon new
/// enough for the overlay options, and an address other nodes can reach. Returns warnings for
/// checks that could not run.
pub async fn preflight(target: &Server, manager_addr: &str) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();
    let target_docker = docker(target)?;
    let version = target_docker
        .system()
        .version()
        .await
        .map_err(|error| failure(&error))?
        .server
        .version;
    let major = version.split('.').next().and_then(|part| part.parse::<u32>().ok());
    if major.is_none_or(|major| major < MIN_DOCKER_MAJOR) {
        return Err(format!(
            "{} runs Docker {version}; Swarm needs {MIN_DOCKER_MAJOR}.10 or newer.",
            target.name
        ));
    }
    if advertise_addr(&target.host, target.public_ip.as_deref()).is_none() {
        warnings.push(format!(
            "{} has no routable address on record; Docker will pick one and may choose an unreachable interface.",
            target.name
        ));
    }

    let executor = ServerExecutor::new(target)?.builders(COMMAND_TIMEOUT);
    let network = OsCli::new(&executor);
    match network
        .network()
        .port_open(manager_addr, MANAGER_PORT.to_string())
        .run()
        .await
    {
        Ok(output) if output.status.success() => {}
        Ok(_) => {
            return Err(format!(
                "{} cannot reach {manager_addr}:{MANAGER_PORT}. Open 2377/tcp, 7946/tcp+udp and 4789/udp between the nodes.",
                target.name
            ));
        }
        // The probe tool is missing or not permitted on this host: say so rather than block the join.
        Err(_) => warnings.push(format!(
            "Could not test whether {} reaches {manager_addr}:{MANAGER_PORT}.",
            target.name
        )),
    }
    Ok(warnings)
}

/// Why a join did not happen: the input or network was wrong, or the daemon refused.
#[derive(Debug, PartialEq)]
pub enum JoinError {
    Rejected(String),
    Remote(String),
}

/// Joins `target` to the cluster `manager` controls, with the token for `role`.
pub async fn join(target: &Server, manager: &Server, role: SwarmRole) -> Result<Vec<String>, JoinError> {
    let manager_docker = docker(manager).map_err(JoinError::Rejected)?;
    let info = status(&manager_docker).await.map_err(JoinError::Remote)?;
    if !info.manager {
        return Err(JoinError::Rejected(format!("{} is not a Swarm manager.", manager.name)));
    }
    let tokens = manager_docker.swarm().join_token();
    let token = tokens
        .get(role)
        .await
        .map_err(|error| JoinError::Remote(failure(&error)))?;
    let manager_addr = info
        .node_addr
        .clone()
        .or_else(|| advertise_addr(&manager.host, manager.public_ip.as_deref()))
        .unwrap_or_else(|| manager.host.clone());

    let warnings = preflight(target, &manager_addr).await.map_err(JoinError::Rejected)?;
    let target_docker = docker(target).map_err(JoinError::Rejected)?;
    let mut join = target_docker
        .swarm()
        .join()
        .token(&token)
        .listen_addr(format!("0.0.0.0:{MANAGER_PORT}"))
        .remote(join_target(&manager_addr));
    if let Some(addr) = advertise_addr(&target.host, target.public_ip.as_deref()) {
        join = join.advertise_addr(addr);
    }
    // The token is a credential, so a failure message must not repeat it.
    join.run()
        .await
        .map(drop)
        .map_err(|error| JoinError::Remote(failure(&error).replace(&token, "[token]")))?;

    Ok(warnings)
}

/// Refreshes the cached `swarm_*` columns from the daemon. A manager controls itself; a worker keeps
/// the manager it joined through. Matching nodes to panel servers happens against `nodes`.
pub async fn sync(server: &mut Server) -> Result<SwarmStatus, String> {
    let docker = docker(server)?;
    let checked = match status(&docker).await {
        Ok(checked) => checked,
        Err(error) => {
            if server.swarm_state.is_some() {
                update!(server {
                    swarm_state: Some("error"),
                    swarm_checked_at: Some(laravel::now()),
                })
                .await
                .map_err(|e| e.to_string())?;
            }
            return Err(error);
        }
    };
    let (state, role, node_id, cluster_id, manager_id) = if checked.active {
        let role = if checked.manager { "manager" } else { "worker" };
        let manager_id = if checked.manager {
            Some(server.id)
        } else {
            server.swarm_manager_server_id.filter(|id| *id != server.id)
        };
        (
            Some(checked.state.clone()),
            Some(role.to_string()),
            checked.node_id.clone(),
            checked.cluster_id.clone().or_else(|| server.swarm_cluster_id.clone()),
            manager_id,
        )
    } else if checked.state == "inactive" {
        (None, None, None, None, None)
    } else {
        (
            Some(checked.state.clone()),
            server.swarm_role.clone(),
            server.swarm_node_id.clone(),
            server.swarm_cluster_id.clone(),
            server.swarm_manager_server_id,
        )
    };
    update!(server {
        swarm_state: state.as_deref(),
        swarm_role: role.as_deref(),
        swarm_node_id: node_id.as_deref(),
        swarm_cluster_id: cluster_id.as_deref(),
        swarm_manager_server_id: manager_id,
        swarm_checked_at: Some(laravel::now()),
    })
    .await
    .map_err(|error| error.to_string())?;

    Ok(checked)
}

/// Whether leaving or demoting would orphan the cluster: this is its last manager.
pub fn is_last_manager(status: &SwarmStatus) -> bool {
    status.manager && status.managers <= 1
}

/// Swarm stacks running on the cluster, so the last manager is not removed from under them.
pub async fn stack_count(docker: &DockerCli) -> Result<usize, String> {
    docker
        .stacks()
        .list()
        .run_json()
        .await
        .map(|stacks| stacks.len())
        .map_err(|error| failure(&error))
}

/// Node label keys the daemon reserves, and values that could be read as another flag.
pub fn valid_label(key: &str, value: &str) -> bool {
    let key_ok = key.len() <= 128
        && key.starts_with(|c: char| c.is_ascii_alphanumeric())
        && key.chars().all(|c| c.is_ascii_alphanumeric() || "_.-/".contains(c))
        && !["com.docker.", "io.docker.", "org.dockerproject."]
            .iter()
            .any(|prefix| key.starts_with(prefix));
    let value_ok = value.len() <= 128
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.:/@+-".contains(c));
    key_ok && value_ok
}

/// Links the user's panel servers to the cluster nodes that share their address, so a node is known
/// as a server (for exec, terminal and backups). Nodes that match no server are left alone.
pub async fn link_members(manager: &Server, nodes: &[SwarmNode]) -> Result<(), String> {
    let Some(cluster_id) = manager.swarm_cluster_id.as_deref() else {
        return Ok(());
    };
    let servers = Server::query()
        .filter(Server::user_id.eq(manager.user_id) & Server::id.ne(manager.id))
        .get()
        .await
        .map_err(|error| error.to_string())?;
    for mut server in servers {
        let Some(node) = nodes
            .iter()
            .find(|node| node.addr == server.host || server.public_ip.as_deref().is_some_and(|ip| ip == node.addr))
        else {
            continue;
        };
        if server.swarm_node_id.as_deref() == Some(node.id.as_str())
            && server.swarm_cluster_id.as_deref() == Some(cluster_id)
        {
            continue;
        }
        update!(server {
            swarm_state: Some("active"),
            swarm_role: Some(node.role.as_str()),
            swarm_node_id: Some(node.id.as_str()),
            swarm_cluster_id: Some(cluster_id),
            swarm_manager_server_id: Some(manager.id),
            swarm_checked_at: Some(laravel::now()),
        })
        .await
        .map_err(|error| error.to_string())?;
    }

    Ok(())
}

/// How the panel's own Swarm service is doing, for the read-only block in Settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct PanelSwarmStatus {
    pub service: String,
    pub image: Option<String>,
    pub image_digest: Option<String>,
    pub replicas_desired: u32,
    pub replicas_running: u32,
    /// Swarm's update state: `updating`, `completed`, `rollback_started`, `rollback_completed`, `paused`...
    pub update_state: Option<String>,
    pub update_message: Option<String>,
    /// `postgres` when the stack has a database service, else `sqlite`.
    pub database: String,
}

/// Reads `docker service inspect` JSON; `running` counts tasks that are up.
pub fn panel_status_from(service: &serde_json::Value, running: u32, postgres: bool, name: &str) -> PanelSwarmStatus {
    let text = |value: &serde_json::Value| value.as_str().filter(|v| !v.is_empty()).map(str::to_string);
    let image = text(&service["Spec"]["TaskTemplate"]["ContainerSpec"]["Image"]);
    let (reference, digest) = match image.as_deref().and_then(|image| image.split_once('@')) {
        Some((reference, digest)) => (Some(reference.to_string()), Some(digest.to_string())),
        None => (image.clone(), None),
    };

    PanelSwarmStatus {
        service: name.to_string(),
        image: reference,
        image_digest: digest,
        replicas_desired: service["Spec"]["Mode"]["Replicated"]["Replicas"]
            .as_u64()
            .and_then(|replicas| u32::try_from(replicas).ok())
            .unwrap_or(0),
        replicas_running: running,
        update_state: text(&service["UpdateStatus"]["State"]),
        update_message: text(&service["UpdateStatus"]["Message"]),
        database: if postgres { "postgres" } else { "sqlite" }.to_string(),
    }
}

pub async fn panel_status(docker: &DockerCli) -> Result<PanelSwarmStatus, String> {
    use crate::services::swarm_stacks::{PANEL_DB_SERVICE, PANEL_SERVICE};
    use os::docker::query::filter::{TaskDesiredState, TaskFilter};

    let service = docker
        .services()
        .inspect_raw(PANEL_SERVICE)
        .await
        .map_err(|error| failure(&error))?;
    let tasks = docker
        .services()
        .ps(PANEL_SERVICE)
        .filter(TaskFilter::desired_state(TaskDesiredState::Running))
        .run_json()
        .await
        .map_err(|error| failure(&error))?;
    let running = tasks
        .iter()
        .filter(|task| task.current_state.starts_with("Running"))
        .count();
    let postgres = docker.services().inspect_raw(PANEL_DB_SERVICE).await.is_ok();

    Ok(panel_status_from(
        &service,
        u32::try_from(running).unwrap_or(u32::MAX),
        postgres,
        PANEL_SERVICE,
    ))
}
