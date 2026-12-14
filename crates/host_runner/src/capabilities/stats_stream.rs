//! Follows `GET /containers/{id}/stats?stream=true` for every running container. Each container
//! owns one socket and one slot holding its newest sample, so a slow reader costs memory bounded
//! by the number of containers and sees current values rather than a backlog.

use super::{docker, exec::Policy, http};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Notify, mpsc};
use wasm_monitor::docker_stats::Container;

/// How often the container list is compared with the open sockets.
const DISCOVER_EVERY: Duration = Duration::from_secs(1);
const LIST_TIMEOUT: Duration = Duration::from_secs(5);
/// Docker sends a sample every second; a socket this quiet is reopened.
const QUIET_LIMIT: Duration = Duration::from_secs(10);
const MAX_STREAMS: usize = 256;
const MAX_SAMPLE_BYTES: usize = 256 * 1024;

#[derive(Default)]
struct Latest {
    lines: Mutex<HashMap<String, String>>,
    changed: Notify,
}

/// Stops its socket when dropped.
struct Reader {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<()>,
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Sends stats lines until the receiver is dropped. Containers are limited to `ids` (names or id
/// prefixes) unless it is empty. Only a failure to reach Docker at the start is returned.
pub async fn follow<T: Send + 'static>(
    policy: Arc<Policy>,
    ids: Vec<String>,
    tx: mpsc::Sender<T>,
    frame: impl Fn(String) -> T,
) -> Result<(), String> {
    let latest = Arc::new(Latest::default());
    let mut readers: HashMap<String, Reader> = HashMap::new();
    let mut listed = false;
    let mut discover = tokio::time::interval(DISCOVER_EVERY);
    discover.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = tx.closed() => return Ok(()),
            _ = discover.tick() => match running(&policy, &ids).await {
                Ok((socket, containers)) => {
                    listed = true;
                    readers.retain(|id, reader| {
                        !reader.thread.is_finished() && containers.iter().any(|c| c.id == *id)
                    });
                    latest.lines.lock().unwrap_or_else(|e| e.into_inner())
                        .retain(|id, _| readers.contains_key(id));
                    for container in containers {
                        if readers.len() < MAX_STREAMS && !readers.contains_key(&container.id) {
                            let id = container.id.clone();
                            match open(&policy, &socket, container, &latest, tx.clone()) {
                                Ok(reader) => drop(readers.insert(id, reader)),
                                Err(error) => tracing::warn!(%error, "could not follow container stats"),
                            }
                        }
                    }
                }
                Err(error) if !listed => return Err(error),
                Err(error) => tracing::debug!(%error, "could not list containers"),
            },
            () = latest.changed.notified() => {
                let lines = std::mem::take(&mut *latest.lines.lock().unwrap_or_else(|e| e.into_inner()));
                for line in lines.into_values() {
                    if tx.send(frame(line)).await.is_err() {
                        return Ok(());
                    }
                }
            }
        }
    }
}

async fn running(policy: &Arc<Policy>, ids: &[String]) -> Result<(String, Vec<Container>), String> {
    let policy = policy.clone();
    let (socket, mut containers) =
        tokio::task::spawn_blocking(move || docker::list(&policy, false, Instant::now() + LIST_TIMEOUT, &|| false))
            .await
            .map_err(|e| e.to_string())??;
    if !ids.is_empty() {
        containers.retain(|container| docker::selected(container, ids));
    }
    Ok((socket, containers))
}

fn open<T: Send + 'static>(
    policy: &Arc<Policy>,
    socket: &str,
    container: Container,
    latest: &Arc<Latest>,
    tx: mpsc::Sender<T>,
) -> Result<Reader, String> {
    let request = http::HttpRequest {
        socket: Some(socket.into()),
        host: None,
        method: "GET".into(),
        path: container.stats_stream_path()?,
        headers: Default::default(),
        body: None,
        timeout_ms: None,
    };
    let stop = Arc::new(AtomicBool::new(false));
    let (policy, latest, stopped) = (policy.clone(), latest.clone(), stop.clone());
    let thread = std::thread::Builder::new()
        .name("container-stats".into())
        .spawn(move || {
            let heard = Cell::new(Instant::now());
            let mut buffered = Vec::new();
            // The stream is meant to outlive any call deadline; cancellation is what ends it.
            let deadline = Instant::now() + Duration::from_secs(365 * 24 * 60 * 60);
            let cancelled = || stopped.load(Ordering::Relaxed) || tx.is_closed() || heard.get().elapsed() > QUIET_LIMIT;
            let result = http::request(&policy, &request, deadline, &cancelled, &mut |data| {
                buffered.extend_from_slice(data);
                while let Some(end) = buffered.iter().position(|&byte| byte == b'\n') {
                    let sample: Vec<u8> = buffered.drain(..=end).collect();
                    heard.set(Instant::now());
                    match container.stream_line(&sample) {
                        Ok(Some(line)) => {
                            latest
                                .lines
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .insert(container.id.clone(), format!("{line}\n"));
                            latest.changed.notify_one();
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::debug!(%error, "unreadable container stats");
                            return false;
                        }
                    }
                }
                buffered.len() <= MAX_SAMPLE_BYTES
            });
            if let Err(error) = result {
                tracing::debug!(%error, "container stats stream ended");
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Reader { stop, thread })
}
