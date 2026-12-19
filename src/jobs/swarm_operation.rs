use laravel::model::update;
use laravel::queue::{Queueable, job};
use os::docker::core::types::{NodeRole, SwarmRole};
use serde::{Deserialize, Serialize};

use crate::actions::server_leases;
use crate::events::{AuditRecorded, SwarmAction, SwarmFailureCode, SwarmOperationChanged, SwarmPhase};
use crate::models::{Server, User};
use crate::services::swarm::{self, JoinError, MoveBlock, NodeChange, NodeChangeError, RemoveNodeError};
use crate::services::swarm_snapshots;

const LEASE_SECONDS: i64 = 11 * 60;

/// One cluster mutation. Each runs as a queued job so it finishes even when the browser disconnects
/// between, say, leaving one cluster and joining the next.
#[derive(Clone, Serialize, Deserialize)]
pub enum SwarmOperation {
    Init {
        server_id: u64,
    },
    Leave {
        server_id: u64,
        force: bool,
    },
    Join {
        server_id: u64,
        manager_server_id: u64,
        role: SwarmRole,
        /// The server is leaving another cluster for this one.
        moving: bool,
    },
    UpdateNode {
        server_id: u64,
        node_id: String,
        change: NodeChange,
    },
    RemoveNode {
        server_id: u64,
        node_id: String,
    },
}

impl SwarmOperation {
    pub fn action(&self) -> SwarmAction {
        match self {
            Self::Init { .. } => SwarmAction::Init,
            Self::Leave { .. } => SwarmAction::Leave,
            Self::Join { moving: true, .. } => SwarmAction::Move,
            Self::Join { .. } => SwarmAction::Join,
            Self::UpdateNode { change, .. } => match change.role {
                Some(NodeRole::Manager) => SwarmAction::Promote,
                Some(NodeRole::Worker) => SwarmAction::Demote,
                None => SwarmAction::Update,
            },
            Self::RemoveNode { .. } => SwarmAction::Remove,
        }
    }

    pub fn server_id(&self) -> u64 {
        match self {
            Self::Init { server_id }
            | Self::Leave { server_id, .. }
            | Self::Join { server_id, .. }
            | Self::UpdateNode { server_id, .. }
            | Self::RemoveNode { server_id, .. } => *server_id,
        }
    }

    pub fn node_id(&self) -> Option<&str> {
        match self {
            Self::UpdateNode { node_id, .. } | Self::RemoveNode { node_id, .. } => Some(node_id),
            _ => None,
        }
    }
}

#[derive(Queueable)]
pub struct RunSwarmOperation {
    pub operation_id: String,
    pub user_id: u64,
    /// The cluster the operation starts in, so clients can mark its card before anything has run.
    pub cluster_id: Option<String>,
    pub operation: SwarmOperation,
}

#[job(timeout = 10.minutes())]
impl RunSwarmOperation {
    pub async fn handle(self) -> laravel::Result<()> {
        self.announce(SwarmPhase::Started).await;

        let outcome = match load(self.operation.server_id()).await {
            Ok(_) => match server_leases::holding(self.operation.server_id(), LEASE_SECONDS, self.run()).await {
                Ok(Some(outcome)) => outcome,
                Ok(None) => Err(Failure::new(
                    SwarmFailureCode::ServerBusy,
                    "Another operation is running on this server. Retry when it finishes.",
                )),
                Err(error) => Err(Failure::remote(error.to_string())),
            },
            Err(failure) => Err(failure),
        };
        self.settle(outcome).await;

        Ok(())
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        self.settle(Err(Failure::remote(format!(
            "The Swarm command did not finish: {error}"
        ))))
        .await;

        Ok(())
    }
}

impl RunSwarmOperation {
    /// Tells every open session the operation is waiting, then queues it; returns its id.
    pub async fn enqueue(
        user_id: u64,
        cluster_id: Option<String>,
        operation: SwarmOperation,
    ) -> laravel::Result<String> {
        let job = Self {
            operation_id: uuid::Uuid::new_v4().simple().to_string(),
            user_id,
            cluster_id,
            operation,
        };
        let operation_id = job.operation_id.clone();
        job.announce(SwarmPhase::Queued).await;
        job.dispatch().await?;

        Ok(operation_id)
    }

    async fn event(&self, phase: SwarmPhase) -> SwarmOperationChanged {
        let workspace_id = Server::find(self.operation.server_id())
            .await
            .ok()
            .flatten()
            .and_then(|server| server.workspace_id);
        SwarmOperationChanged {
            user_id: self.user_id,
            workspace_id,
            operation_id: self.operation_id.clone(),
            action: self.operation.action(),
            phase,
            server_id: self.operation.server_id(),
            node_id: self.operation.node_id().map(str::to_string),
            cluster_id: self.cluster_id.clone(),
            message: None,
            code: None,
            warnings: Vec::new(),
        }
    }

    async fn announce(&self, phase: SwarmPhase) {
        send(self.event(phase).await).await;
    }

    /// Stores and pushes the fresh state of every cluster the operation touched, before its outcome is
    /// announced, so clients already show the result when they hear it. A failure may have changed a
    /// cluster halfway, so it is read too.
    async fn publish_snapshots(&self, extra: &[u64]) {
        let mut ids = vec![self.operation.server_id()];
        if let SwarmOperation::Join { manager_server_id, .. } = &self.operation {
            ids.push(*manager_server_id);
        }
        ids.extend_from_slice(extra);
        ids.sort_unstable();
        ids.dedup();
        if let Err(error) = swarm_snapshots::capture(&ids).await {
            tracing::warn!(%error, "Could not refresh the Swarm snapshot after an operation");
        }
    }

    async fn settle(&self, outcome: Result<Done, Failure>) {
        let extra = outcome.as_ref().map(|done| done.refresh.clone()).unwrap_or_default();
        self.publish_snapshots(&extra).await;
        let event = match outcome {
            Ok(done) => SwarmOperationChanged {
                message: Some(done.message),
                warnings: done.warnings,
                cluster_id: done.cluster_id.or_else(|| self.cluster_id.clone()),
                ..self.event(SwarmPhase::Completed).await
            },
            Err(failure) => SwarmOperationChanged {
                message: Some(failure.message),
                code: Some(failure.code),
                ..self.event(SwarmPhase::Failed).await
            },
        };
        send(event).await;
    }

    async fn run(&self) -> Result<Done, Failure> {
        match &self.operation {
            SwarmOperation::Init { server_id } => self.init(*server_id).await,
            SwarmOperation::Leave { server_id, force } => self.leave(*server_id, *force).await,
            SwarmOperation::Join {
                server_id,
                manager_server_id,
                role,
                ..
            } => self.join(*server_id, *manager_server_id, *role).await,
            SwarmOperation::UpdateNode {
                server_id,
                node_id,
                change,
            } => self.update_node(*server_id, node_id, change.clone()).await,
            SwarmOperation::RemoveNode { server_id, node_id } => self.remove_node(*server_id, node_id).await,
        }
    }

    async fn init(&self, server_id: u64) -> Result<Done, Failure> {
        let mut server = load(server_id).await?;
        let docker = docker(&server)?;
        let status = swarm::status(&docker).await.map_err(Failure::remote)?;
        if status.active {
            return Err(Failure::new(
                SwarmFailureCode::SwarmActive,
                "This server is already part of a Swarm.",
            ));
        }

        swarm::init(
            &docker,
            swarm::advertise_addr(&server.host, server.public_ip.as_deref()).as_deref(),
        )
        .await
        .map_err(Failure::remote)?;
        swarm::ensure_overlay_networks(&docker).await.map_err(Failure::remote)?;
        swarm::sync(&mut server).await.map_err(Failure::remote)?;
        self.audit(&server, "server.swarm_initialized").await;

        Ok(Done::new(format!("Swarm initialized on {}.", server.name)).in_cluster(server.swarm_cluster_id))
    }

    async fn leave(&self, server_id: u64, force: bool) -> Result<Done, Failure> {
        let mut server = load(server_id).await?;
        let docker = docker(&server)?;
        let status = swarm::status(&docker).await.map_err(Failure::remote)?;
        if !force && swarm::is_last_manager(&status) && swarm::stack_count(&docker).await.map_err(Failure::remote)? > 0
        {
            return Err(Failure::new(
                SwarmFailureCode::LastManager,
                "This is the last manager and Swarm stacks are still running. Remove them first, or leave with force.",
            ));
        }
        let previous_cluster_id = status.cluster_id.clone().or_else(|| server.swarm_cluster_id.clone());
        let survivor = swarm::surviving_manager(&server).await;
        if let (Some((_, survivor)), Some(node_id), true) = (&survivor, status.node_id.as_deref(), status.manager) {
            swarm::demote_leaving(survivor, node_id).await;
        }
        // Docker only lets a manager leave when forced; the panel's own guard above is the safety net.
        swarm::leave(&docker, force || status.manager)
            .await
            .map_err(Failure::remote)?;
        if let (Some((_, survivor)), Some(node_id)) = (&survivor, status.node_id.as_deref()) {
            swarm::forget_left_node(survivor, node_id).await;
        }
        swarm::sync(&mut server).await.map_err(Failure::remote)?;
        self.audit(&server, "server.swarm_left").await;

        let mut done = Done::new(format!("{} left the Swarm.", server.name)).in_cluster(status.cluster_id);
        if let Some((survivor, _)) = &survivor {
            done.refresh.push(survivor.id);
        }
        done.refresh
            .extend(cluster_managers(server.user_id, previous_cluster_id.as_deref(), &[server.id]).await);

        Ok(done)
    }

    async fn join(&self, server_id: u64, manager_server_id: u64, role: SwarmRole) -> Result<Done, Failure> {
        let mut server = load(server_id).await?;
        let manager = load(manager_server_id).await?;
        let own_docker = docker(&server)?;
        let status = swarm::status(&own_docker).await.map_err(Failure::remote)?;
        let previous_cluster_id = status.cluster_id.clone().or_else(|| server.swarm_cluster_id.clone());
        let previous_manager = server
            .swarm_manager_server_id
            .filter(|id| *id != server.id && *id != manager.id);
        if status.active || status.state != "inactive" {
            // An empty one-node Swarm (or a stale leftover) is replaced in the same step; a member of a
            // live cluster is moved out of it cleanly first.
            if swarm::is_replaceable(&own_docker, &status)
                .await
                .map_err(Failure::remote)?
            {
                swarm::leave(&own_docker, true).await.map_err(Failure::remote)?;
            } else {
                swarm::leave_for_move(&server, &own_docker, &status)
                    .await
                    .map_err(|block| match block {
                        MoveBlock::Remote(message) => Failure::remote(message),
                        block => Failure::new(SwarmFailureCode::from_code(block.code()), block.message()),
                    })?;
            }
        }

        swarm::purge_ghosts(&server, &manager).await;

        let joined = swarm::join(&server, &manager, role)
            .await
            .map_err(|error| match error {
                JoinError::Rejected(message) => Failure::new(SwarmFailureCode::InvalidInput, message),
                JoinError::Remote(message) => Failure::remote(message),
            })?;

        let cluster_id = match swarm::status(&docker(&manager)?).await {
            Ok(status) => status.cluster_id,
            Err(_) => manager.swarm_cluster_id.clone(),
        };
        update!(server {
            swarm_manager_server_id: Some(manager.id),
            swarm_cluster_id: cluster_id.as_deref(),
        })
        .await
        .map_err(Failure::remote)?;
        swarm::sync(&mut server).await.map_err(Failure::remote)?;
        self.audit(&server, "server.swarm_joined").await;

        let verb = if self.operation.action() == SwarmAction::Move {
            "moved to"
        } else {
            "joined"
        };
        let mut done =
            Done::new(format!("{} {verb} {} as {}.", server.name, manager.name, joined.role)).in_cluster(cluster_id);
        done.warnings = joined.warnings;
        // Every surviving manager of the cluster it left must drop the node too, or its card keeps showing a ghost until a reload.
        done.refresh.extend(previous_manager);
        done.refresh
            .extend(cluster_managers(server.user_id, previous_cluster_id.as_deref(), &[server.id, manager.id]).await);

        Ok(done)
    }

    async fn update_node(&self, server_id: u64, node_id: &str, change: NodeChange) -> Result<Done, Failure> {
        let server = load(server_id).await?;
        let (manager, docker) = control(&server).await?;
        if change.role == Some(NodeRole::Worker) {
            let status = swarm::status(&docker).await.map_err(Failure::remote)?;
            let nodes = swarm::nodes(&docker, status.node_id.as_deref())
                .await
                .map_err(Failure::remote)?;
            let target_is_manager = nodes
                .iter()
                .any(|node| node.id == node_id && node.role == NodeRole::Manager);
            if target_is_manager
                && let Some(block) = swarm::check_demote(&docker, node_id).await.map_err(Failure::remote)?
            {
                return Err(Failure::new(SwarmFailureCode::from_code(block.code()), block.message()));
            }
            if target_is_manager && swarm::is_last_manager(&status) {
                return Err(Failure::new(
                    SwarmFailureCode::LastManager,
                    "This is the cluster's last manager; promote another node before demoting it.",
                ));
            }
        }
        swarm::change_node(&manager, &docker, node_id, change)
            .await
            .map_err(|error| match error {
                NodeChangeError::Offline(message) => Failure::new(SwarmFailureCode::NodeOffline, message),
                NodeChangeError::Stateful(message) => Failure::new(SwarmFailureCode::StatefulServices, message),
                NodeChangeError::Unreachable(message) => Failure::new(SwarmFailureCode::ManagerUnreachable, message),
                NodeChangeError::Remote(message) => Failure::remote(message),
            })?;
        self.audit(&server, "server.swarm_node_updated").await;

        Ok(Done::new("Node updated.").refreshing(manager.id))
    }

    async fn remove_node(&self, server_id: u64, node_id: &str) -> Result<Done, Failure> {
        let server = load(server_id).await?;
        let (manager, docker) = control(&server).await?;
        swarm::remove_node_cleanly(&manager, &docker, node_id)
            .await
            .map_err(|error| match error {
                RemoveNodeError::LastManager => Failure::new(
                    SwarmFailureCode::LastManager,
                    "This is the cluster's last manager; promote another node (or remove the workers) before removing it.",
                ),
                RemoveNodeError::CurrentNode => Failure::new(
                    SwarmFailureCode::CurrentNode,
                    "This is the manager the panel is connected to; use Leave Swarm instead.",
                ),
                RemoveNodeError::Remote(message) => Failure::remote(message),
            })?;
        self.audit(&server, "server.swarm_node_removed").await;

        Ok(Done::new("Node removed.").refreshing(manager.id))
    }

    async fn audit(&self, server: &Server, action: &str) {
        if let Ok(Some(user)) = User::find(self.user_id).await {
            AuditRecorded::emit(&user, action, "infrastructure", "server", Some(&server.name), None).await;
        }
    }
}

struct Done {
    message: String,
    warnings: Vec<String>,
    cluster_id: Option<String>,
    /// Other servers whose cluster changed and must be read again.
    refresh: Vec<u64>,
}

impl Done {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            warnings: Vec::new(),
            cluster_id: None,
            refresh: Vec::new(),
        }
    }

    fn refreshing(mut self, server_id: u64) -> Self {
        self.refresh.push(server_id);
        self
    }

    fn in_cluster(mut self, cluster_id: Option<String>) -> Self {
        self.cluster_id = cluster_id;
        self
    }
}

struct Failure {
    code: SwarmFailureCode,
    message: String,
}

impl Failure {
    fn new(code: SwarmFailureCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    fn remote(message: impl ToString) -> Self {
        Self::new(SwarmFailureCode::RemoteFailed, message.to_string())
    }
}

async fn send(event: SwarmOperationChanged) {
    if let Err(error) = event.dispatch().await {
        tracing::warn!(%error, "Could not broadcast a Swarm operation update");
    }
}

async fn load(server_id: u64) -> Result<Server, Failure> {
    Server::find(server_id)
        .await
        .map_err(Failure::remote)?
        .ok_or_else(|| Failure::new(SwarmFailureCode::InvalidInput, "The server no longer exists."))
}

fn docker(server: &Server) -> Result<os::docker::DockerCli, Failure> {
    swarm::docker(server).map_err(|error| Failure::new(SwarmFailureCode::HostUnavailable, error))
}

/// The client of the server that runs cluster commands for `server`: itself, or the manager it joined.
async fn control(server: &Server) -> Result<(Server, os::docker::DockerCli), Failure> {
    swarm::control(server)
        .await
        .map_err(|error| Failure::new(SwarmFailureCode::HostUnavailable, error))
}

async fn cluster_managers(user_id: u64, cluster_id: Option<&str>, exclude: &[u64]) -> Vec<u64> {
    let Some(cluster_id) = cluster_id else {
        return Vec::new();
    };
    Server::query()
        .filter(Server::user_id.eq(user_id))
        .filter(Server::swarm_cluster_id.eq(cluster_id))
        .get()
        .await
        .unwrap_or_default()
        .into_iter()
        .filter(|server| server.swarm_manager() && !exclude.contains(&server.id))
        .map(|server| server.id)
        .collect()
}
