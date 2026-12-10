use agent_grpc::client::Client;
use dashmap::DashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use super::types::Metrics;
use tokio::sync::oneshot;

pub struct GrpcConn {
    pub client: Client,
    pub replaced: oneshot::Sender<()>,
}

struct GrpcEntry {
    link: u64,
    client: Client,
    replaced: Option<oneshot::Sender<()>>,
}

/// Live `host_runner` links of this web process. Register it once with `app.instance(..)`.
#[derive(Default)]
pub struct AgentRegistry {
    grpc: DashMap<u64, GrpcEntry>,
    metrics: DashMap<u64, Metrics>,
    next_link: AtomicU64,
}

impl AgentRegistry {
    /// Last writer wins: a redialed tunnel replaces the stale one. Returns this link's id, which
    /// `remove_grpc` needs: a host redials under the same instance id, so only the link id tells the
    /// replaced session's teardown apart from the live one it must not touch.
    pub fn register_grpc(&self, server_id: u64, conn: GrpcConn) -> u64 {
        let link = self.next_link.fetch_add(1, Ordering::Relaxed) + 1;
        let entry = GrpcEntry {
            link,
            client: conn.client,
            replaced: Some(conn.replaced),
        };
        if let Some(GrpcEntry {
            replaced: Some(replaced),
            ..
        }) = self.grpc.insert(server_id, entry)
        {
            let _ = replaced.send(());
        }
        link
    }

    /// Removes the entry only while it still belongs to `link`; a replaced session removes nothing.
    pub fn remove_grpc(&self, server_id: u64, link: u64) -> bool {
        let removed = self.grpc.remove_if(&server_id, |_, entry| entry.link == link).is_some();
        if removed {
            self.metrics.remove(&server_id);
        }
        removed
    }

    pub fn is_connected(&self, server_id: u64) -> bool {
        self.grpc.contains_key(&server_id)
    }

    /// The live gRPC client for a server, if its `host_runner` is connected to this process.
    pub fn grpc_client(&self, server_id: u64) -> Option<Client> {
        self.grpc.get(&server_id).map(|entry| entry.client.clone())
    }

    pub fn record_metrics(&self, server_id: u64, metrics: Metrics) {
        self.metrics.insert(server_id, metrics);
    }

    pub fn latest_metrics(&self, server_id: u64) -> Option<Metrics> {
        self.metrics.get(&server_id).map(|entry| entry.clone())
    }
}
