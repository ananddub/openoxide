//! Turns the `monitor` module's JSON counters into the metric points the panel streams.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use agent_grpc::v1::ServerMetricPoint;
use tonic::Status;

pub const STREAM_EVERY: Duration = Duration::from_secs(1);

/// One reading of the host's cumulative counters; CPU usage is the change between two of them.
#[derive(Clone, Debug, Default)]
pub struct Counters {
    cpu_total: f64,
    cpu_idle: f64,
    mem_total_kb: f64,
    mem_available_kb: f64,
    disk_used: f64,
    disk_total: f64,
    net_rx: f64,
    net_tx: f64,
    uptime: f64,
    load1: f64,
}

impl Counters {
    pub fn parse(json: &str) -> Result<Self, Status> {
        let value: serde_json::Value = serde_json::from_str(json).map_err(|e| Status::internal(e.to_string()))?;
        let n = |key: &str| value[key].as_f64().unwrap_or(0.0);
        Ok(Self {
            cpu_total: n("cpu_total"),
            cpu_idle: n("cpu_idle"),
            mem_total_kb: n("mem_total_kb"),
            mem_available_kb: n("mem_available_kb"),
            disk_used: n("disk_used"),
            disk_total: n("disk_total"),
            net_rx: n("net_rx"),
            net_tx: n("net_tx"),
            uptime: n("uptime"),
            load1: n("load1"),
        })
    }

    /// CPU is the busy share since `previous`; without one there is nothing to compare, so 0.
    pub fn point(&self, previous: Option<&Counters>) -> ServerMetricPoint {
        let cpu = previous
            .map(|previous| (self.cpu_total - previous.cpu_total, self.cpu_idle - previous.cpu_idle))
            .filter(|(total, _)| *total > 0.0)
            .map_or(0.0, |(total, idle)| (100.0 * (1.0 - idle / total)).clamp(0.0, 100.0));
        let gb = |bytes: f64| bytes / 1e9;
        let kb_gb = |kb: f64| kb * 1024.0 / 1e9;
        ServerMetricPoint {
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0),
            cpu,
            mem_used_gb: kb_gb(self.mem_total_kb - self.mem_available_kb),
            mem_total_gb: kb_gb(self.mem_total_kb),
            disk_used_gb: gb(self.disk_used),
            disk_total_gb: gb(self.disk_total),
            network_in: self.net_rx,
            network_out: self.net_tx,
            uptime: self.uptime as u64,
            load1: self.load1,
        }
    }
}
