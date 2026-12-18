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

use crate::models::{Server, ServerStatus};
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

/// A node's reachability as the swarm manager reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeState {
    Ready,
    Down,
    Disconnected,
    #[default]
    Unknown,
}

impl NodeState {
    fn from_docker(state: &str) -> Self {
        match state {
            "ready" => Self::Ready,
            "down" => Self::Down,
            "disconnected" => Self::Disconnected,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SwarmNode {
    pub id: String,
    pub hostname: String,
    pub role: NodeRole,
    pub availability: NodeAvailability,
    pub status: NodeState,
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
                role: node.spec.role,
                availability: node.spec.availability.parse().unwrap_or(NodeAvailability::Active),
                status: NodeState::from_docker(&node.status.state),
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
    nodes.sort_by(|a, b| (a.role != NodeRole::Manager, &a.hostname).cmp(&(b.role != NodeRole::Manager, &b.hostname)));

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

/// Why a node could not be removed.
#[derive(Debug, PartialEq)]
pub enum RemoveNodeError {
    LastManager,
    /// The node is the one the panel talks to; it can only leave the Swarm itself.
    CurrentNode,
    Remote(String),
}

/// The panel server that runs `node`, matched by its recorded node id, then by address or hostname.
pub fn registered_server<'a>(servers: &'a [Server], node: &SwarmNode) -> Option<&'a Server> {
    servers
        .iter()
        .find(|server| server.swarm_node_id.as_deref() == Some(node.id.as_str()))
        .or_else(|| {
            servers.iter().find(|server| {
                !node.addr.is_empty()
                    && (server.host == node.addr || server.public_ip.as_deref() == Some(node.addr.as_str()))
                    || server.host == node.hostname
            })
        })
}

/// Whether `node` is the only manager while workers still depend on it.
pub fn is_last_manager_of_others(listed: &[SwarmNode], node: &SwarmNode) -> bool {
    node.role == NodeRole::Manager
        && listed.iter().filter(|n| n.role == NodeRole::Manager).count() <= 1
        && listed.len() > 1
}

/// Removes a node in one step. An online node that is a registered server is demoted when it is a
/// manager and made to leave first; then `node rm --force` drops it from the manager's list.
/// The node the panel is connected to leaves on its own: it dissolves a 1-node Swarm, or steps down
/// in favour of a surviving manager.
pub async fn remove_node_cleanly(manager: &Server, docker: &DockerCli, node_id: &str) -> Result<(), RemoveNodeError> {
    let status = status(docker).await.map_err(RemoveNodeError::Remote)?;
    let listed = nodes(docker, status.node_id.as_deref())
        .await
        .map_err(RemoveNodeError::Remote)?;
    if let Some(node) = listed.iter().find(|node| node.id == node_id) {
        if is_last_manager_of_others(&listed, node) {
            return Err(RemoveNodeError::LastManager);
        }
        if node.current {
            return leave_current(manager, docker, node, listed.len() == 1).await;
        }
        if node.status == NodeState::Ready {
            let servers = Server::query()
                .filter(Server::user_id.eq(manager.user_id))
                .get()
                .await
                .map_err(|error| RemoveNodeError::Remote(error.to_string()))?;
            // A server that has since joined another cluster is not this cluster's member any more.
            let in_this_cluster = |server: &&Server| {
                server.swarm_cluster_id.is_none() || server.swarm_cluster_id == manager.swarm_cluster_id
            };
            if let Some(server) = registered_server(&servers, node).filter(in_this_cluster) {
                leave_member(docker, node, server.clone()).await;
            }
        }
    }
    remove_node(docker, node_id, true)
        .await
        .map_err(RemoveNodeError::Remote)
}

async fn leave_current(
    server: &Server,
    docker: &DockerCli,
    node: &SwarmNode,
    alone: bool,
) -> Result<(), RemoveNodeError> {
    let survivor = if alone { None } else { surviving_manager(server).await };
    if !alone && survivor.is_none() {
        return Err(RemoveNodeError::CurrentNode);
    }
    if let Some((_, survivor)) = &survivor {
        demote_leaving(survivor, &node.id).await;
    }
    leave(docker, true).await.map_err(RemoveNodeError::Remote)?;
    if let Some((_, survivor)) = &survivor {
        forget_left_node(survivor, &node.id).await;
    }
    clear_swarm_fields(server.clone()).await;
    Ok(())
}

async fn clear_swarm_fields(mut server: Server) {
    let _ = update!(server {
        swarm_state: None::<&str>,
        swarm_role: None::<&str>,
        swarm_node_id: None::<&str>,
        swarm_cluster_id: None::<&str>,
        swarm_manager_server_id: None::<u64>,
        swarm_checked_at: Some(laravel::now()),
    })
    .await;
}

/// Best effort: a node that cannot be reached still gets force-removed from the manager's list.
async fn leave_member(manager_docker: &DockerCli, node: &SwarmNode, server: Server) {
    if node.role == NodeRole::Manager {
        let demote = NodeChange {
            role: Some(NodeRole::Worker),
            ..NodeChange::default()
        };
        if update_node(manager_docker, &node.id, demote).await.is_err() {
            return;
        }
    }
    let Ok(member_docker) = docker(&server) else {
        return;
    };
    if leave(&member_docker, true).await.is_ok() {
        clear_swarm_fields(server).await;
    }
}

/// Another online manager of the cluster `server` belongs to, which keeps running after it leaves.
pub async fn surviving_manager(server: &Server) -> Option<(Server, DockerCli)> {
    let cluster_id = server.swarm_cluster_id.as_deref()?;
    let others = Server::query()
        .filter(Server::user_id.eq(server.user_id) & Server::swarm_cluster_id.eq(cluster_id))
        .get()
        .await
        .ok()?;
    others
        .into_iter()
        .filter(|other| other.id != server.id && other.swarm_manager() && other.status == ServerStatus::Online)
        .find_map(|other| docker(&other).ok().map(|docker| (other, docker)))
}

/// Demotes a leaving manager so the survivors keep their quorum, before it leaves.
pub async fn demote_leaving(survivor: &DockerCli, node_id: &str) {
    let demote = NodeChange {
        role: Some(NodeRole::Worker),
        ..NodeChange::default()
    };
    let _ = update_node(survivor, node_id, demote).await;
}

/// Drops the node that left from the survivor's list, so it does not stay behind as a `down` ghost.
pub async fn forget_left_node(survivor: &DockerCli, node_id: &str) {
    let _ = remove_node(survivor, node_id, true).await;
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
        ExecError::CommandFailed { stderr, .. } if !stderr.trim().is_empty() => friendly_error(stderr.trim()),
        other => friendly_error(&other.to_string()),
    }
}

/// Plain-English, actionable wording for the Docker Swarm errors people hit most; anything else
/// passes through unchanged.
pub fn friendly_error(stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    let known = [
        (
            &["connection refused", "no route to host", "i/o timeout"][..],
            "Could not reach the other server. Check that it is online and that ports 2377/tcp, 7946/tcp+udp and 4789/udp are open between the nodes.",
        ),
        (
            &["quorum", "no leader elected", "rpc error: code = deadline"][..],
            "The cluster has lost quorum, so it cannot change. Bring the other managers back online, or leave the Swarm on the remaining node and start a new one.",
        ),
        (
            &["already part of a swarm", "this node is already"][..],
            "This server is already part of a Swarm. Leave it first, then try again.",
        ),
        (&["raft memberlist"][..], LOST_NODE_MESSAGE),
        (
            &["not down", "must be down"][..],
            "That node is still connected. Wait for it to go offline, or have it leave the Swarm first.",
        ),
    ];
    known
        .iter()
        .find(|(needles, _)| needles.iter().any(|needle| lower.contains(needle)))
        .map_or_else(|| stderr.to_string(), |(_, message)| (*message).to_string())
}

/// Whether a server holds nothing worth keeping in its Swarm: not in one, or a manager alone in it
/// with no stacks, so a join can replace it.
pub async fn is_replaceable(docker: &DockerCli, status: &SwarmStatus) -> Result<bool, String> {
    if !status.active {
        return Ok(true);
    }
    if !status.manager || status.nodes > 1 {
        return Ok(false);
    }
    Ok(stack_count(docker).await? == 0)
}

/// Takes `server` out of the cluster it is in, and drops it from that cluster's node list, so a join
/// into another cluster leaves no `down` ghost behind. Returns false when it cannot go: the last
/// manager of a cluster that still has other nodes.
pub async fn leave_for_move(server: &Server, docker: &DockerCli, status: &SwarmStatus) -> Result<bool, String> {
    let node_id = status.node_id.as_deref();
    if status.manager {
        let Some((_, survivor)) = surviving_manager(server).await else {
            return Ok(false);
        };
        if let Some(node_id) = node_id {
            demote_leaving(&survivor, node_id).await;
        }
        leave(docker, true).await?;
        if let Some(node_id) = node_id {
            forget_left_node(&survivor, node_id).await;
        }
        return Ok(true);
    }
    let manager = control(server).await.ok();
    leave(docker, true).await?;
    if let (Some((_, manager)), Some(node_id)) = (&manager, node_id) {
        forget_left_node(manager, node_id).await;
    }
    Ok(true)
}

/// Whether `node` is a `down` leftover of `server` from a cluster it has since left.
pub fn is_ghost_of(server: &Server, node: &SwarmNode) -> bool {
    node.status == NodeState::Down && registered_server(std::slice::from_ref(server), node).is_some()
}

/// Best effort: drops `down` ghosts of `server` from every other online manager the user owns, so a
/// server that joined or moved into a cluster does not linger as `Offline` in the clusters it left.
/// Unreachable managers are skipped after a short wait.
pub async fn purge_ghosts(server: &Server) {
    const WAIT: std::time::Duration = std::time::Duration::from_secs(8);
    let managers = Server::query()
        .filter(Server::user_id.eq(server.user_id))
        .get()
        .await
        .unwrap_or_default();
    for manager in managers
        .iter()
        .filter(|other| other.id != server.id && other.swarm_manager() && other.status == ServerStatus::Online)
    {
        let Ok(docker) = docker(manager) else { continue };
        let _ = tokio::time::timeout(WAIT, async {
            let Ok(listed) = nodes(&docker, None).await else { return };
            for node in listed.iter().filter(|node| is_ghost_of(server, node)) {
                let _ = remove_node(&docker, &node.id, true).await;
            }
        })
        .await;
    }
}

/// The docker client of the server that runs cluster commands for `server`, with that server. A
/// worker's commands go to its manager, so nothing here ever reaches `stack deploy` on a worker. A
/// manager that does not answer is skipped for another online manager of the same cluster.
pub async fn control(server: &Server) -> Result<(Server, DockerCli), String> {
    let primary = server.control_server().await?;
    let primary_docker = docker(&primary)?;
    if server.swarm_role.is_none() || is_live_manager(&primary_docker).await {
        return Ok((primary, primary_docker));
    }
    for other in cluster_managers(&primary).await {
        if let Ok(other_docker) = docker(&other)
            && is_live_manager(&other_docker).await
        {
            return Ok((other, other_docker));
        }
    }
    Err("No manager of this cluster is reachable right now. Bring a manager back online and try again.".to_string())
}

async fn is_live_manager(docker: &DockerCli) -> bool {
    status(docker).await.is_ok_and(|status| status.manager)
}

/// The other online managers recorded for `server`'s cluster.
async fn cluster_managers(server: &Server) -> Vec<Server> {
    let Some(cluster_id) = server.swarm_cluster_id.as_deref() else {
        return Vec::new();
    };
    let others = Server::query()
        .filter(Server::user_id.eq(server.user_id) & Server::swarm_cluster_id.eq(cluster_id))
        .get()
        .await
        .unwrap_or_default();
    others
        .into_iter()
        .filter(|other| other.id != server.id && other.swarm_manager() && other.status == ServerStatus::Online)
        .collect()
}

/// Shown when a node's role cannot change because the cluster lost track of it and the server
/// behind it cannot be reached either.
pub const STALE_NODE_MESSAGE: &str = "The cluster no longer tracks this node and its server is offline, so its role cannot change. Bring the server online and try again.";

/// What the daemon's "can't find manager in raft memberlist" reads as.
const LOST_NODE_MESSAGE: &str =
    "The cluster has lost track of this node. Bring its server online so it can be re-attached, then try again.";

/// Whether the daemon refused a role change because the node is missing from the Raft membership.
pub fn is_stale_raft_error(message: &str) -> bool {
    let lower = message.to_lowercase();
    lower.contains("raft memberlist") || message == LOST_NODE_MESSAGE
}

/// Why a manager must not be demoted right now.
#[derive(Debug, PartialEq, Eq)]
pub enum DemoteBlock {
    /// No other manager answers, so the demotion would break the Raft quorum.
    NoReachableManager,
    /// The panel's own task runs on this node and needs `node.role == manager`.
    HostsPanel,
}

impl DemoteBlock {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoReachableManager => "no_reachable_manager",
            Self::HostsPanel => "hosts_panel",
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            Self::NoReachableManager => {
                "No other manager is reachable, so demoting this one would break the cluster's quorum. Bring another manager online (or promote a ready node) first."
            }
            Self::HostsPanel => {
                "The panel itself runs on this node and must stay on a manager. Move the panel to another manager before demoting it."
            }
        }
    }
}

/// Whether a manager answers: ready, and its Raft member reports `reachable`.
pub fn is_reachable_manager(node: &SwarmNode) -> bool {
    node.role == NodeRole::Manager
        && node.status == NodeState::Ready
        && node.reachability.as_deref() == Some("reachable")
}

/// The pure part of the demotion guard. `None` means the manager can step down without taking a
/// service or the quorum with it.
pub fn demote_blocker(listed: &[SwarmNode], target: &SwarmNode, hosts_panel: bool) -> Option<DemoteBlock> {
    if target.role != NodeRole::Manager {
        return None;
    }
    if !listed
        .iter()
        .any(|node| node.id != target.id && is_reachable_manager(node))
    {
        return Some(DemoteBlock::NoReachableManager);
    }
    hosts_panel.then_some(DemoteBlock::HostsPanel)
}

/// Whether a running task of the panel service sits on `target`.
async fn panel_runs_on(docker: &DockerCli, target: &SwarmNode) -> bool {
    use crate::services::swarm_stacks::PANEL_SERVICE;
    use os::docker::query::filter::{TaskDesiredState, TaskFilter};

    let tasks = docker
        .services()
        .ps(PANEL_SERVICE)
        .filter(TaskFilter::desired_state(TaskDesiredState::Running))
        .run_json()
        .await
        .unwrap_or_default();
    tasks.iter().any(|task| task.node == target.hostname)
}

/// Checks that demoting `node_id` leaves quorum intact and the panel where it needs to be.
pub async fn check_demote(docker: &DockerCli, node_id: &str) -> Result<Option<DemoteBlock>, String> {
    let status = status(docker).await?;
    let listed = nodes(docker, status.node_id.as_deref()).await?;
    let Some(target) = listed.iter().find(|node| node.id == node_id) else {
        return Ok(None);
    };
    let hosts_panel = target.role == NodeRole::Manager && panel_runs_on(docker, target).await;
    Ok(demote_blocker(&listed, target, hosts_panel))
}

/// Whether a node has to be emptied before `swarm leave --force`, which kills what still runs on it.
pub fn needs_drain_before_leave(running_tasks: usize) -> bool {
    running_tasks > 0
}

const DRAIN_WAIT: Duration = Duration::from_secs(120);
const DRAIN_POLL: Duration = Duration::from_secs(3);

async fn running_tasks(docker: &DockerCli, node_id: &str) -> Result<usize, String> {
    use os::docker::query::filter::{TaskDesiredState, TaskFilter};

    let tasks = docker
        .nodes()
        .ps(node_id)
        .filter(TaskFilter::desired_state(TaskDesiredState::Running))
        .run_json()
        .await
        .map_err(|error| failure(&error))?;
    Ok(tasks
        .iter()
        .filter(|task| task.current_state.starts_with("Running"))
        .count())
}

/// Drains the node and waits for its tasks to be rescheduled elsewhere. On failure the node is made
/// active again so nothing is left half-drained.
async fn drain_node(manager_docker: &DockerCli, node_id: &str) -> Result<(), String> {
    let drain = NodeChange {
        availability: Some(NodeAvailability::Drain),
        ..NodeChange::default()
    };
    update_node(manager_docker, node_id, drain).await?;

    let deadline = tokio::time::Instant::now() + DRAIN_WAIT;
    loop {
        if !needs_drain_before_leave(running_tasks(manager_docker, node_id).await?) {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            let restore = NodeChange {
                availability: Some(NodeAvailability::Active),
                ..NodeChange::default()
            };
            let _ = update_node(manager_docker, node_id, restore).await;
            return Err(
                "The node still runs tasks that could not move to another node, so it was left in the Swarm untouched."
                    .to_string(),
            );
        }
        tokio::time::sleep(DRAIN_POLL).await;
    }
}

/// Why a node change did not happen.
#[derive(Debug, PartialEq)]
pub enum NodeChangeError {
    /// The node is gone from the cluster and its server cannot be reached to re-attach it.
    Offline(String),
    /// Services with local data or a pin run here, so the node cannot be drained and re-joined.
    Stateful(String),
    Remote(String),
}

/// Whether a service's `docker service inspect` spec ties it to this node's disk or to the node
/// itself: a bind or local volume mount, or a placement constraint on one node, a label or the
/// manager role.
pub fn pins_state(service: &serde_json::Value) -> bool {
    let template = &service["Spec"]["TaskTemplate"];
    let stores_data = template["ContainerSpec"]["Mounts"].as_array().is_some_and(|mounts| {
        mounts
            .iter()
            .any(|mount| matches!(mount["Type"].as_str(), Some("bind" | "volume")))
    });
    let pinned = template["Placement"]["Constraints"]
        .as_array()
        .is_some_and(|constraints| {
            constraints.iter().filter_map(|c| c.as_str()).any(|c| {
                let c = c.replace(' ', "");
                c.contains("==")
                    && !c.contains("!=")
                    && (c.starts_with("node.hostname")
                        || c.starts_with("node.id")
                        || c.starts_with("node.role==manager")
                        || c.starts_with("node.labels"))
            })
        });
    stores_data || pinned
}

/// The services with a running task on `node_id` that `pins_state` flags.
async fn stateful_services_on(docker: &DockerCli, node_id: &str) -> Result<Vec<String>, String> {
    use os::docker::query::filter::{TaskDesiredState, TaskFilter};

    let tasks = docker
        .nodes()
        .ps(node_id)
        .filter(TaskFilter::desired_state(TaskDesiredState::Running))
        .run_json()
        .await
        .map_err(|error| failure(&error))?;
    let mut names: Vec<String> = tasks
        .iter()
        .filter(|task| task.current_state.starts_with("Running"))
        .filter_map(|task| task.name.rsplit_once('.').map(|(service, _)| service.to_string()))
        .collect();
    names.sort();
    names.dedup();
    let mut stateful = Vec::new();
    for name in names {
        let spec = docker
            .services()
            .inspect_raw(&name)
            .await
            .map_err(|error| failure(&error))?;
        if pins_state(&spec) {
            stateful.push(name);
        }
    }
    Ok(stateful)
}

pub fn stateful_message(services: &[String]) -> String {
    format!(
        "Stateful services ({}) keep data on this node's disk, so it cannot safely leave and re-join the cluster automatically. Move or back up their data first.",
        services.join(", ")
    )
}

/// Applies `change` to a node. A role switch the manager refuses because the node is stale in Raft
/// is retried by detaching the registered, reachable server and joining it back with the new role.
pub async fn change_node(
    manager: &Server,
    docker: &DockerCli,
    node_id: &str,
    change: NodeChange,
) -> Result<(), NodeChangeError> {
    let Some(role) = change.role else {
        return update_node(docker, node_id, change)
            .await
            .map_err(NodeChangeError::Remote);
    };
    let rest = NodeChange {
        role: None,
        availability: change.availability,
        add_labels: change.add_labels.clone(),
        remove_labels: change.remove_labels.clone(),
    };
    let first = update_node(docker, node_id, change).await;
    match first {
        Err(message) if is_stale_raft_error(&message) => {}
        other => return other.map_err(NodeChangeError::Remote),
    }

    let offline = || NodeChangeError::Offline(STALE_NODE_MESSAGE.to_string());
    let status = status(docker).await.map_err(NodeChangeError::Remote)?;
    let listed = nodes(docker, status.node_id.as_deref())
        .await
        .map_err(NodeChangeError::Remote)?;
    let node = listed.iter().find(|node| node.id == node_id).ok_or_else(offline)?;
    let servers = Server::query()
        .filter(Server::user_id.eq(manager.user_id))
        .get()
        .await
        .map_err(|error| NodeChangeError::Remote(error.to_string()))?;
    let target = registered_server(&servers, node)
        .filter(|server| server.id != manager.id)
        .ok_or_else(offline)?
        .clone();
    let target_docker = self::docker(&target).map_err(|_| offline())?;
    if status_of(&target_docker).await.is_none() {
        return Err(offline());
    }

    reattach(manager, docker, target, node_id, role, rest).await
}

async fn status_of(docker: &DockerCli) -> Option<SwarmStatus> {
    status(docker).await.ok()
}

/// `swarm leave --force` on the target, `node rm --force` on the live manager, then a join back
/// with `role`; the cached `swarm_*` columns follow.
async fn reattach(
    manager: &Server,
    manager_docker: &DockerCli,
    mut target: Server,
    node_id: &str,
    role: NodeRole,
    rest: NodeChange,
) -> Result<(), NodeChangeError> {
    let target_docker = docker(&target).map_err(NodeChangeError::Remote)?;
    let stateful = stateful_services_on(manager_docker, node_id)
        .await
        .map_err(NodeChangeError::Remote)?;
    if !stateful.is_empty() {
        return Err(NodeChangeError::Stateful(stateful_message(&stateful)));
    }
    // `leave --force` kills the node's tasks mid-request; let them reschedule first.
    drain_node(manager_docker, node_id)
        .await
        .map_err(NodeChangeError::Remote)?;
    leave(&target_docker, true).await.map_err(NodeChangeError::Remote)?;
    // The node may already be gone from the list once the target has left.
    let _ = remove_node(manager_docker, node_id, true).await;

    let swarm_role = match role {
        NodeRole::Manager => SwarmRole::Manager,
        NodeRole::Worker => SwarmRole::Worker,
    };
    join(&target, manager, swarm_role).await.map_err(|error| match error {
        JoinError::Rejected(message) | JoinError::Remote(message) => NodeChangeError::Remote(message),
    })?;

    let manager_id = match role {
        NodeRole::Manager => target.id,
        NodeRole::Worker => manager.id,
    };
    let cluster_id = manager.swarm_cluster_id.clone();
    update!(target {
        swarm_cluster_id: cluster_id.as_deref(),
        swarm_manager_server_id: Some(manager_id),
    })
    .await
    .map_err(|error| NodeChangeError::Remote(error.to_string()))?;
    sync(&mut target).await.map_err(NodeChangeError::Remote)?;

    let has_rest = rest.availability.is_some() || !rest.add_labels.is_empty() || !rest.remove_labels.is_empty();
    if let (true, Some(new_id)) = (has_rest, target.swarm_node_id.as_deref()) {
        update_node(manager_docker, new_id, rest)
            .await
            .map_err(NodeChangeError::Remote)?;
    }

    Ok(())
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
        let role = node.role.to_string();
        update!(server {
            swarm_state: Some("active"),
            swarm_role: Some(role.as_str()),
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
}

/// Reads `docker service inspect` JSON; `running` counts tasks that are up.
pub fn panel_status_from(service: &serde_json::Value, running: u32, name: &str) -> PanelSwarmStatus {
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
    }
}

pub async fn panel_status(docker: &DockerCli) -> Result<PanelSwarmStatus, String> {
    use crate::services::swarm_stacks::PANEL_SERVICE;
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

    Ok(panel_status_from(
        &service,
        u32::try_from(running).unwrap_or(u32::MAX),
        PANEL_SERVICE,
    ))
}
