use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Container {
    pub id: String,
    pub names: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Stats {
    name: Option<String>,
    cpu_stats: Cpu,
    precpu_stats: Cpu,
    memory_stats: Memory,
    networks: Option<BTreeMap<String, Interface>>,
    blkio_stats: BlockIo,
    pids_stats: Pids,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Cpu {
    cpu_usage: CpuUsage,
    system_cpu_usage: u64,
    online_cpus: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CpuUsage {
    total_usage: u64,
    percpu_usage: Option<Vec<u64>>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Memory {
    usage: u64,
    limit: u64,
    stats: Option<MemoryCache>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MemoryCache {
    total_inactive_file: Option<u64>,
    inactive_file: Option<u64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Interface {
    rx_bytes: u64,
    tx_bytes: u64,
}

#[derive(Default, Deserialize)]
struct BlockIo {
    io_service_bytes_recursive: Option<Vec<BlockDevice>>,
}

#[derive(Deserialize)]
struct BlockDevice {
    op: String,
    value: u64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Pids {
    current: u64,
}

#[derive(Serialize)]
struct StatsLine<'a> {
    #[serde(rename = "ID")]
    id: &'a str,
    #[serde(rename = "Container")]
    container: &'a str,
    #[serde(rename = "Name")]
    name: &'a str,
    #[serde(rename = "CPUPerc")]
    cpu: String,
    #[serde(rename = "MemUsage")]
    memory: String,
    #[serde(rename = "MemPerc")]
    memory_percent: String,
    #[serde(rename = "NetIO")]
    network: String,
    #[serde(rename = "BlockIO")]
    block: String,
    #[serde(rename = "PIDs")]
    pids: String,
}

impl Container {
    pub fn stats_path(&self) -> Result<String, String> {
        if self.id.is_empty() || !self.id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err("Docker returned an invalid container ID".into());
        }
        Ok(format!("/containers/{}/stats?stream=false", self.id))
    }

    pub fn stats_stream_path(&self) -> Result<String, String> {
        Ok(self.stats_path()?.replace("stream=false", "stream=true"))
    }

    /// One line of the streaming endpoint. A socket's first sample has no earlier CPU reading, and a
    /// stopped container reports none at all; neither is a measurement.
    pub fn stream_line(&self, body: &[u8]) -> Result<Option<String>, String> {
        let stats: Stats = decode(200, false, body)?;
        if stats.precpu_stats.system_cpu_usage == 0 || stats.cpu_stats.system_cpu_usage == 0 {
            return Ok(None);
        }
        self.line(stats).map(Some)
    }

    pub fn stats_line(&self, status: u16, truncated: bool, body: &[u8]) -> Result<Option<String>, String> {
        if status == 404 {
            return Ok(None); // The container disappeared after listing.
        }
        self.line(decode(status, truncated, body)?).map(Some)
    }

    fn line(&self, stats: Stats) -> Result<String, String> {
        let cpu = stats.cpu_stats;
        let previous = stats.precpu_stats;
        let cores = if cpu.online_cpus > 0 {
            cpu.online_cpus
        } else {
            cpu.cpu_usage.percpu_usage.as_ref().map_or(0, |cpus| cpus.len() as u64)
        };
        let system_delta = cpu.system_cpu_usage.saturating_sub(previous.system_cpu_usage);
        let cpu_delta = cpu.cpu_usage.total_usage.saturating_sub(previous.cpu_usage.total_usage);
        let cpu_percent = if previous.system_cpu_usage > 0 && system_delta > 0 {
            cpu_delta as f64 / system_delta as f64 * cores as f64 * 100.0
        } else {
            0.0
        };
        let memory = stats.memory_stats;
        // Docker CLI removes reclaimable cache, using different counters on cgroup v1 and v2.
        let cache = memory
            .stats
            .and_then(|stats| stats.total_inactive_file.or(stats.inactive_file))
            .filter(|&cache| cache < memory.usage)
            .unwrap_or(0);
        let used = memory.usage - cache;
        let limit = memory.limit;
        let mem_percent = if limit > 0 {
            used as f64 / limit as f64 * 100.0
        } else {
            0.0
        };
        let name = stats
            .name
            .as_deref()
            .or_else(|| self.names.first().map(String::as_str))
            .unwrap_or(&self.id)
            .trim_start_matches('/');
        let (mut rx, mut tx) = (0u64, 0u64);
        for network in stats.networks.iter().flat_map(|interfaces| interfaces.values()) {
            rx = rx.saturating_add(network.rx_bytes);
            tx = tx.saturating_add(network.tx_bytes);
        }
        let (mut read, mut write) = (0u64, 0u64);
        for device in stats.blkio_stats.io_service_bytes_recursive.into_iter().flatten() {
            if device.op.eq_ignore_ascii_case("read") {
                read = read.saturating_add(device.value);
            } else if device.op.eq_ignore_ascii_case("write") {
                write = write.saturating_add(device.value);
            }
        }
        let id = self.id.get(..12).unwrap_or(&self.id);
        let line = StatsLine {
            id,
            container: id,
            name,
            cpu: format!("{cpu_percent:.2}%"),
            memory: format!("{used}B / {limit}B"),
            memory_percent: format!("{mem_percent:.2}%"),
            network: format!("{rx}B / {tx}B"),
            block: format!("{read}B / {write}B"),
            pids: stats.pids_stats.current.to_string(),
        };
        serde_json::to_string(&line).map_err(|e| e.to_string())
    }
}

pub fn decode<T: DeserializeOwned>(status: u16, truncated: bool, body: &[u8]) -> Result<T, String> {
    if status != 200 {
        return Err(format!("Docker HTTP request returned {status}"));
    }
    if truncated {
        return Err("Docker HTTP response exceeded the size limit".into());
    }
    serde_json::from_slice(body).map_err(|e| format!("invalid Docker JSON: {e}"))
}
