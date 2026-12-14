//! Container CPU and memory read from the Engine API, for servers without a host link. The API is
//! usually a socket forwarded over SSH; a server that refuses that has no usage figures.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use os::docker::{DockerApi, DockerStreamEvent};
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{sleep, timeout};
use wasm_monitor::docker_stats::Container;

use crate::services::agent::grpc::parse_stats_line;
use crate::services::agent::types::ContainerStat;

/// How often the container list is compared with the open streams.
const DISCOVER_EVERY: Duration = Duration::from_secs(1);
/// Docker sends a sample every second; a stream this quiet is reopened.
const QUIET_LIMIT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const SNAPSHOT_REQUESTS: usize = 8;
const MAX_STREAMS: usize = 256;
const MAX_SAMPLE_BYTES: usize = 256 * 1024;

/// One sample of every running container. Docker takes a second or two to answer each request.
pub async fn snapshot(api: &DockerApi) -> Result<Vec<ContainerStat>, String> {
    let containers = running(api).await?;
    let samples = futures_util::stream::iter(containers)
        .map(|container| sample(api, container))
        .buffer_unordered(SNAPSHOT_REQUESTS)
        .filter_map(std::future::ready)
        .collect();
    timeout(Duration::from_secs(30), samples)
        .await
        .map_err(|_| "Docker took too long to report container usage".to_string())
}

/// Streams the usage of every running container into `record`, following additions and removals,
/// until listing them fails. Dropping the future closes every stream.
pub async fn follow(api: DockerApi, record: impl Fn(ContainerStat) + Send + Sync + 'static) -> Result<(), String> {
    let record = Arc::new(record);
    let mut streams = JoinSet::new();
    let mut open: HashMap<String, AbortHandle> = HashMap::new();
    loop {
        let containers = running(&api).await?;
        open.retain(|id, stream| {
            let keep = !stream.is_finished() && containers.iter().any(|container| container.id == *id);
            if !keep {
                stream.abort();
            }
            keep
        });
        for container in containers {
            if open.len() < MAX_STREAMS && !open.contains_key(&container.id) {
                let id = container.id.clone();
                let stream = follow_one(api.clone(), container, record.clone());
                open.insert(id, streams.spawn(stream));
            }
        }
        while streams.try_join_next().is_some() {}
        sleep(DISCOVER_EVERY).await;
    }
}

async fn running(api: &DockerApi) -> Result<Vec<Container>, String> {
    timeout(REQUEST_TIMEOUT, api.get_json("/containers/json"))
        .await
        .map_err(|_| "Docker did not list its containers in time".to_string())?
        .map_err(|error| error.to_string())
}

/// `None` for a container that disappeared or did not answer.
async fn sample(api: &DockerApi, container: Container) -> Option<ContainerStat> {
    let path = container.stats_path().ok()?;
    let body = timeout(REQUEST_TIMEOUT, api.request("GET", &path, None))
        .await
        .ok()?
        .ok()?;
    let line = container.stats_line(200, false, &body).ok()??;
    parse_stats_line(&line)
}

async fn follow_one(api: DockerApi, container: Container, record: Arc<impl Fn(ContainerStat)>) {
    let Ok(path) = container.stats_stream_path() else {
        return;
    };
    let (chunks, mut received) = mpsc::channel(4);
    let request = api.request_stream("GET", &path, None, chunks);
    let read = async {
        let mut buffered = Vec::new();
        while let Ok(Some(DockerStreamEvent::Stdout(data) | DockerStreamEvent::Stderr(data))) =
            timeout(QUIET_LIMIT, received.recv()).await
        {
            buffered.extend(data);
            while let Some(end) = buffered.iter().position(|&byte| byte == b'\n') {
                let line: Vec<u8> = buffered.drain(..=end).collect();
                if let Ok(Some(line)) = container.stream_line(&line)
                    && let Some(stat) = parse_stats_line(&line)
                {
                    record(stat);
                }
            }
            if buffered.len() > MAX_SAMPLE_BYTES {
                return;
            }
        }
    };
    tokio::select! {
        result = request => if let Err(error) = result {
            tracing::debug!(%error, "Container stats stream ended");
        },
        () = read => {}
    }
}

#[cfg(test)]
#[path = "container_usage_test.rs"]
mod tests;
