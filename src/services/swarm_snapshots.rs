//! The cached Swarm snapshot per server: page loads read it from the database, and at most one
//! sync per server runs at a time. Every finished read is pushed to the owner's sessions.

use laravel::model::{create, update};
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::events::{ClusterSnapshot, SwarmServerState, SwarmSnapshotsChanged};
use crate::jobs::SyncSwarm;
use crate::models::{Server, SwarmSnapshot};
use crate::services::{agent, swarm};

/// A snapshot younger than this is served as it is; no host is asked.
const FRESH_SECONDS: u64 = 25;
/// How long a queued or running sync holds its server; a job that died frees it after this.
const CLAIM_SECONDS: i64 = 90;

/// What asking for a sync did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncRequest {
    /// The snapshot is within its TTL.
    Fresh,
    /// A sync for this server is already queued or running; its result reaches everyone.
    InFlight,
    /// This request queued the sync.
    Queued,
}

impl SyncRequest {
    /// Whether a snapshot is on its way to the clients.
    pub fn pending(self) -> bool {
        self != Self::Fresh
    }
}

pub fn snapshot(row: SwarmSnapshot) -> ClusterSnapshot {
    ClusterSnapshot {
        server_id: row.server_id,
        overview: row.overview(),
        error: row.error,
        synced_at: row.synced_at,
    }
}

/// The stored snapshots of `server_ids`, for the ones that have been read at least once.
pub async fn cached(server_ids: &[u64]) -> laravel::Result<Vec<ClusterSnapshot>> {
    let rows = SwarmSnapshot::query()
        .filter(SwarmSnapshot::server_id.is_in(server_ids.to_vec()))
        .get()
        .await?;

    Ok(rows
        .into_iter()
        .filter(|row| row.synced_at.is_some())
        .map(snapshot)
        .collect())
}

/// Queues one sync for `server_id` unless its snapshot is fresh (skipped when `force`) or another sync holds it.
pub async fn request(server_id: u64, force: bool) -> laravel::Result<SyncRequest> {
    let row = row(server_id).await?;
    if !force && row.synced_at.is_some_and(|at| at > agent::seconds_ago(FRESH_SECONDS)) {
        return Ok(SyncRequest::Fresh);
    }

    let until: Timestamp = laravel::now().plus(CLAIM_SECONDS.seconds()).into();
    let free = SwarmSnapshot::sync_until.is_null() | SwarmSnapshot::sync_until.lt(laravel::now());
    let claimed = update!(SwarmSnapshot::query().filter(SwarmSnapshot::id.eq(row.id)).filter(free) {
        sync_until: Some(until),
    })
    .await?;
    if claimed == 0 {
        return Ok(SyncRequest::InFlight);
    }
    SyncSwarm { server_id }.dispatch().await?;

    Ok(SyncRequest::Queued)
}

/// Frees the server for the next sync.
pub async fn release(server_id: u64) -> laravel::Result<()> {
    update!(SwarmSnapshot::query().filter(SwarmSnapshot::server_id.eq(server_id)) {
        sync_until: None::<Timestamp>,
    })
    .await?;

    Ok(())
}

/// Reads the Swarm of each server, stores the results, and pushes them in one broadcast.
pub async fn capture(server_ids: &[u64]) -> laravel::Result<()> {
    let mut owner = None;
    let mut snapshots = Vec::new();
    for &server_id in server_ids {
        let Some(mut server) = Server::find(server_id).await? else {
            continue;
        };
        owner = Some((server.user_id, server.workspace_id));
        snapshots.push(read(&mut server).await?);
    }
    let Some((user_id, workspace_id)) = owner else {
        return Ok(());
    };

    let same_workspace = match workspace_id {
        Some(id) => Server::workspace_id.eq(id),
        None => Server::workspace_id.is_null(),
    };
    let servers = Server::query()
        .filter(Server::user_id.eq(user_id) & same_workspace)
        .order_by(Server::id.asc())
        .get()
        .await?;
    let event = SwarmSnapshotsChanged {
        user_id,
        workspace_id,
        snapshots,
        clusters: swarm::clusters(&servers),
        servers: servers
            .iter()
            .map(|server| SwarmServerState {
                id: server.id,
                swarm_role: server.swarm_role.clone(),
                swarm_state: server.swarm_state.clone(),
                swarm_node_id: server.swarm_node_id.clone(),
                swarm_cluster_id: server.swarm_cluster_id.clone(),
            })
            .collect(),
    };
    if let Err(error) = event.dispatch().await {
        tracing::warn!(%error, "Could not broadcast the Swarm snapshot");
    }

    Ok(())
}

async fn read(server: &mut Server) -> laravel::Result<ClusterSnapshot> {
    let row = row(server.id).await?;
    let outcome = swarm::overview(server).await;
    if let Ok(overview) = &outcome
        && overview.status.manager
        && let Err(error) = swarm::link_members(server, &overview.nodes).await
    {
        tracing::warn!(server = server.id, %error, "swarm nodes were not linked to servers");
    }
    let now: Timestamp = laravel::now().into();
    // An unreachable host keeps its last good overview and only records why the read failed.
    let stored = match &outcome {
        Ok(overview) => serde_json::to_string(overview).ok(),
        Err(_) => row.state.clone(),
    };
    let error = outcome.as_ref().err().cloned();
    update!(SwarmSnapshot::query().filter(SwarmSnapshot::id.eq(row.id)) {
        state: stored.as_deref(),
        error: error.as_deref(),
        synced_at: Some(now),
    })
    .await?;

    Ok(ClusterSnapshot {
        server_id: server.id,
        overview: stored.and_then(|raw| serde_json::from_str(&raw).ok()),
        error,
        synced_at: Some(now),
    })
}

async fn row(server_id: u64) -> laravel::Result<SwarmSnapshot> {
    if let Some(row) = SwarmSnapshot::query()
        .filter(SwarmSnapshot::server_id.eq(server_id))
        .first()
        .await?
    {
        return Ok(row);
    }
    // A concurrent first visit may insert the row first; the unique index keeps one and the loser reads it.
    let _ = create!(SwarmSnapshot { server_id }).await;

    SwarmSnapshot::query()
        .filter(SwarmSnapshot::server_id.eq(server_id))
        .first()
        .await?
        .ok_or_else(|| laravel::Error::msg("the Swarm snapshot row could not be created"))
}
