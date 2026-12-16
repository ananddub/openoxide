//! Host CPU and memory of a server reached only over SSH, sampled from `/proc` once a second
//! while a page is subscribed to the server's channel. The samples take the same path as a host
//! link's: the registry, the `agent.metrics` broadcast and a history row at most every minute.

use std::time::{Duration, Instant};

use os::OsCli;
use os::exec::{CommandExecutor, ExecResult};
use os::system::usage::{CpuTimes, MemInfo, parse_cpu_times, parse_loadavg, parse_meminfo, parse_proc_uptime};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

use crate::models::Server;
use crate::services::agent::AgentRegistry;
use crate::services::agent::session::{METRIC_ROW_INTERVAL, broadcast_metrics, store_metrics};
use crate::services::agent::types::Metrics;
use crate::services::containers::has_viewers;
use crate::services::server_executor::ServerExecutor;

const SAMPLE_EVERY: Duration = Duration::from_secs(1);
const SAMPLE_TIMEOUT: Duration = Duration::from_secs(5);
const VIEWER_CHECK_EVERY: Duration = Duration::from_secs(3);
const IDLE_PAUSE: Duration = Duration::from_secs(2);
/// Each attempt opens an SSH connection, so a failing server is not hammered.
const SSH_RETRY_PAUSE: Duration = Duration::from_secs(10);

/// One reading of the `/proc` files that usage is made of.
struct Reading {
    cpu: CpuTimes,
    mem: MemInfo,
    load1: f64,
}

/// Samples the server while it is watched, until dropped.
pub async fn publish(server: Server) {
    let mut last_row: Option<Instant> = None;
    loop {
        if !has_viewers(server.id).await {
            sleep(IDLE_PAUSE).await;
            continue;
        }
        if let Err(error) = follow(&server, &mut last_row).await {
            tracing::debug!(server_id = server.id, %error, "Host usage stopped");
            sleep(SSH_RETRY_PAUSE).await;
        }
    }
}

/// Samples until the last viewer leaves or reading fails.
async fn follow(server: &Server, last_row: &mut Option<Instant>) -> Result<(), String> {
    let registry = laravel::resolve::<AgentRegistry>().await.map_err(|e| e.to_string())?;
    let executor = ServerExecutor::new(server)?.ssh_command_executor().await?;
    let started = Instant::now();
    let booted = read_uptime(&executor).await.unwrap_or(0);
    let mut previous: Option<Reading> = None;
    let mut tick = interval(SAMPLE_EVERY);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut viewers_checked = Instant::now();
    loop {
        tick.tick().await;
        if viewers_checked.elapsed() >= VIEWER_CHECK_EVERY {
            if !has_viewers(server.id).await {
                return Ok(());
            }
            viewers_checked = Instant::now();
        }
        let reading = timeout(SAMPLE_TIMEOUT, read(&executor))
            .await
            .map_err(|_| "the server did not answer in time".to_string())??;
        if let Some(earlier) = previous.as_ref()
            && let Some(cpu_percent) = reading.cpu.percent_since(&earlier.cpu)
        {
            let uptime = booted.saturating_add(started.elapsed().as_secs());
            let metrics = metrics_from(cpu_percent, &reading.mem, reading.load1, uptime);
            registry.record_metrics(server.id, metrics.clone());
            if last_row.is_none_or(|at| at.elapsed() >= METRIC_ROW_INTERVAL) {
                match store_metrics(server.id, &metrics).await {
                    Ok(_) => *last_row = Some(Instant::now()),
                    Err(error) => tracing::warn!(server_id = server.id, %error, "Could not store server metrics"),
                }
            }
            broadcast_metrics(server.id, &metrics).await;
        }
        previous = Some(reading);
    }
}

async fn read(executor: &CommandExecutor) -> Result<Reading, String> {
    let system = OsCli::new(executor);
    let (stat, meminfo, loadavg) = tokio::try_join!(
        system.system().cpu_times().run(),
        system.system().meminfo().run(),
        system.system().loadavg().run(),
    )
    .map_err(|error| error.to_string())?;
    Ok(Reading {
        cpu: parse_cpu_times(&stat.stdout).ok_or("unreadable /proc/stat")?,
        mem: parse_meminfo(&meminfo.stdout).ok_or("unreadable /proc/meminfo")?,
        load1: parse_loadavg(&loadavg.stdout).ok_or("unreadable /proc/loadavg")?,
    })
}

async fn read_uptime(executor: &CommandExecutor) -> Option<u64> {
    let output: ExecResult<_> = OsCli::new(executor).system().proc_uptime().run().await;
    parse_proc_uptime(&output.ok()?.stdout)
}

/// Disk and network are not sampled over SSH, so they stay zero.
pub fn metrics_from(cpu_percent: f64, mem: &MemInfo, load1: f64, uptime_seconds: u64) -> Metrics {
    Metrics {
        cpu_percent,
        mem_used: mem.used(),
        mem_total: mem.total,
        disk_used: 0,
        disk_total: 0,
        load1,
        uptime_seconds,
        net_rx: 0,
        net_tx: 0,
        containers_running: 0,
    }
}
