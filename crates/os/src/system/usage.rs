//! Pure parsers for the `/proc` files behind live CPU and memory usage. The text comes from the
//! typed `SystemCli` readers (`cpu_times`, `meminfo`, `loadavg`, `proc_uptime`).

/// Cumulative CPU jiffies of the whole host; usage is the change between two readings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuTimes {
    pub total: u64,
    pub idle: u64,
}

impl CpuTimes {
    /// Busy share in percent since `earlier`; `None` when no time has passed.
    pub fn percent_since(&self, earlier: &CpuTimes) -> Option<f64> {
        let total = self.total.checked_sub(earlier.total).filter(|total| *total > 0)?;
        let idle = self.idle.saturating_sub(earlier.idle).min(total);
        Some(100.0 * (1.0 - idle as f64 / total as f64))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemInfo {
    pub total: u64,
    pub available: u64,
}

impl MemInfo {
    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
}

/// Reads the aggregate `cpu` line of `/proc/stat`; idle counts `iowait` as the kernel's own tools do.
pub fn parse_cpu_times(stat: &str) -> Option<CpuTimes> {
    let line = stat
        .lines()
        .find(|line| line.split_whitespace().next() == Some("cpu"))?;
    let fields: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .map_while(|field| field.parse().ok())
        .collect();
    if fields.len() < 4 {
        return None;
    }
    // guest and guest_nice are already counted inside user and nice.
    let total = fields.iter().take(8).sum();
    let idle = fields[3] + fields.get(4).copied().unwrap_or(0);
    Some(CpuTimes { total, idle })
}

/// Reads `MemTotal` and `MemAvailable` of `/proc/meminfo` as bytes.
pub fn parse_meminfo(meminfo: &str) -> Option<MemInfo> {
    let kib = |name: &str| -> Option<u64> {
        let line = meminfo.lines().find_map(|line| line.strip_prefix(name))?;
        line.strip_prefix(':')?.split_whitespace().next()?.parse::<u64>().ok()
    };
    let total = kib("MemTotal")?.checked_mul(1024)?;
    let available = kib("MemAvailable")?.checked_mul(1024)?;
    Some(MemInfo {
        total,
        available: available.min(total),
    })
}

/// The one-minute load average of `/proc/loadavg`.
pub fn parse_loadavg(loadavg: &str) -> Option<f64> {
    loadavg.split_whitespace().next()?.parse().ok()
}

/// Whole seconds of `/proc/uptime`.
pub fn parse_proc_uptime(uptime: &str) -> Option<u64> {
    let seconds: f64 = uptime.split_whitespace().next()?.parse().ok()?;
    (seconds >= 0.0).then_some(seconds as u64)
}
