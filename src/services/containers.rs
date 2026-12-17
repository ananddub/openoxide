//! Live view of the panel's containers on a server: state, start time and usage. Usage is read
//! from the Docker socket, by the host over its link or by the panel over SSH.
//! Nothing here is stored; samples are pushed over Echo or returned to a polling page.

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use agent_grpc::v1::StreamStatsRequest;
use hmac::{Hmac, Mac};
use laravel::cache::{self, Lock};
use laravel::config::broadcasting::{Broadcasting, ConnectionConfig};
use laravel::context::Context;
use laravel::http::client as http;
use laravel::time::ToSpan;
use os::exec::ExecError;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use tokio::sync::Notify;
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, sleep_until};
use tokio_util::task::AbortOnDropHandle;

use crate::events::ContainersSampled;
use crate::models::Server;
use crate::services::agent::AgentRegistry;
use crate::services::agent::grpc::{self, parse_stats_line};
use crate::services::agent::types::ContainerStat;
use crate::services::container_usage;
use crate::services::host_usage;
use crate::services::server_executor::{Route, ServerExecutor, route};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const SERVER_CHANNELS: &str = "private-servers.";
const SSH_RETRY_PAUSE: Duration = Duration::from_secs(10);
/// How often the channel is checked for viewers while there are some.
const CHECK_EVERY: Duration = Duration::from_secs(1);
const IDLE_PAUSE: Duration = Duration::from_secs(2);
/// How often states, restarts and added or removed containers are picked up.
const LIST_EVERY: Duration = Duration::from_secs(2);
const PUBLISH_GAP: Duration = Duration::from_millis(500);
const WARM_UP: Duration = Duration::from_secs(4);
/// Usage older than this is no longer shown.
const STALE_AFTER: Duration = Duration::from_secs(10);
const LIST_STALE_AFTER: Duration = Duration::from_secs(10);
const VIEWER_CHECK_TIMEOUT: Duration = Duration::from_secs(3);
/// Keeps each broadcast under Reverb's 10 kB message limit.
const CONTAINERS_PER_EVENT: usize = 25;
/// Swarm stack tasks carry no compose labels, so their namespace stands in for the working directory.
const INSPECT_FORMAT: &str = r#"{{.Name}}|{{with index .Config.Labels "com.docker.stack.namespace"}}/opt/openoxide/compose/{{.}}{{else}}{{index .Config.Labels "com.docker.compose.project.working_dir"}}{{end}}|{{index .Config.Labels "com.docker.compose.service"}}{{index .Config.Labels "com.docker.swarm.service.name"}}|{{.State.Status}}|{{.State.StartedAt}}|{{.HostConfig.Memory}}"#;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveContainer {
    pub service_id: u64,
    pub name: String,
    /// The compose service the container belongs to.
    pub service: Option<String>,
    pub state: String,
    pub started_at: Option<String>,
    pub cpu_percent: Option<f64>,
    pub mem_used: Option<u64>,
    /// The configured cap; `0` when the container is unlimited.
    pub mem_limit: u64,
}

#[derive(Deserialize)]
struct ChannelInfo {
    occupied: bool,
}

#[derive(Deserialize)]
struct OccupiedChannels {
    channels: HashMap<String, serde_json::Value>,
}

/// The panel service id behind a container, stack or compose project name: `63`, `openoxide-svc-63`,
/// `openoxide-svc-63_app.1.<task>` (a Swarm task) or `openoxide-svc-63-db-1`.
pub fn panel_service_id(name: &str) -> Option<u64> {
    let rest = name.strip_prefix("openoxide-svc-").unwrap_or(name);
    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let (id, tail) = rest.split_at(digits);
    if !tail.is_empty() && !tail.starts_with(['_', '-', '.']) {
        return None;
    }
    id.parse().ok()
}

impl LiveContainer {
    /// Reads one `docker inspect` line, ignoring containers the panel does not manage.
    pub fn parse(line: &str) -> Option<Self> {
        let [name, working_dir, service, state, started_at, memory] =
            line.trim().split('|').collect::<Vec<_>>().try_into().ok()?;
        let name = name.trim_start_matches('/');
        // The working directory label still matches when the compose file sets its own project name.
        let service_id = panel_service_id(name).or_else(|| {
            // A stack built from a repository works in a subdirectory of its own.
            panel_service_id(working_dir.strip_prefix("/opt/openoxide/compose/")?.split('/').next()?)
        })?;

        Some(Self {
            service_id,
            name: name.to_string(),
            // A stack task's service is named `{stack}_{service}`.
            service: (!service.is_empty()).then(|| {
                let stack = format!("openoxide-svc-{service_id}_");
                let compose = format!("{service_id}_");
                service
                    .strip_prefix(&stack)
                    .or_else(|| service.strip_prefix(&compose))
                    .unwrap_or(service)
                    .to_string()
            }),
            state: state.to_string(),
            // Docker keeps the last start time of a stopped container.
            started_at: (state == "running").then(|| started_at.to_string()),
            cpu_percent: None,
            mem_used: None,
            mem_limit: memory.parse().unwrap_or(0),
        })
    }
}

/// One snapshot, for a polling page.
pub async fn sample(executor: &ServerExecutor) -> Result<Vec<LiveContainer>, String> {
    let mut containers = list(executor).await?;
    if containers.iter().all(|container| container.state != "running") {
        return Ok(containers);
    }
    let usage = match executor.route() {
        // The socket is only reachable through the process holding the host link; elsewhere the
        // page gets states without usage and waits for the broadcast.
        Route::Grpc => match executor.grpc_client().await {
            Some(client) => grpc::collect_stats(client)
                .await
                .ok_or("Could not read container stats")?,
            None => Vec::new(),
        },
        Route::Ssh => ssh_snapshot(executor).await.unwrap_or_else(|error| {
            tracing::warn!(%error, "Could not read container usage over SSH");
            Vec::new()
        }),
    };
    let latest = Latest::default();
    usage.into_iter().for_each(|stat| latest.record(stat));
    latest.apply(&mut containers);
    Ok(containers)
}

/// The panel's containers and their states, without usage.
async fn list(executor: &ServerExecutor) -> Result<Vec<LiveContainer>, String> {
    match list_once(executor).await {
        // A redeploy can remove a container between listing it and inspecting it.
        Err(error) if error.contains("No such container") => list_once(executor).await,
        result => result,
    }
}

async fn list_once(executor: &ServerExecutor) -> Result<Vec<LiveContainer>, String> {
    let docker = executor.docker(COMMAND_TIMEOUT);
    let containers = docker.containers();
    let failed = |error: ExecError| error.to_string();

    let ids = containers.ps().all().quiet().run().await.map_err(failed)?.stdout;
    let mut ids = ids.split_whitespace();
    let Some(first) = ids.next() else {
        return Ok(Vec::new());
    };

    let inspect = containers
        .inspect_cmd(first)
        .containers(ids)
        .format(INSPECT_FORMAT)
        .run()
        .await
        .map_err(failed)?;
    Ok(inspect.stdout.lines().filter_map(LiveContainer::parse).collect())
}

async fn ssh_snapshot(executor: &ServerExecutor) -> Result<Vec<ContainerStat>, String> {
    container_usage::snapshot(&executor.docker_api_over_ssh().await?).await
}

/// The newest usage of each container. A newer sample replaces the older one, so a slow publisher
/// never builds a backlog.
#[derive(Default)]
struct Latest {
    samples: Mutex<HashMap<String, (Instant, f64, u64)>>,
    changed: Notify,
}

impl Latest {
    fn record(&self, stat: ContainerStat) {
        let mut samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        samples.retain(|_, (at, ..)| at.elapsed() < STALE_AFTER);
        samples.insert(stat.name, (Instant::now(), stat.cpu_percent, stat.mem_used));
        self.changed.notify_one();
    }

    /// Fills in fresh usage; `false` while a running container has none.
    fn apply(&self, containers: &mut [LiveContainer]) -> bool {
        let samples = self.samples.lock().unwrap_or_else(|e| e.into_inner());
        let mut complete = true;
        for container in containers.iter_mut().filter(|container| container.state == "running") {
            match samples.get(&container.name) {
                Some(&(at, cpu_percent, mem_used)) if at.elapsed() < STALE_AFTER => {
                    container.cpu_percent = Some(cpu_percent);
                    container.mem_used = Some(mem_used);
                }
                _ => complete = false,
            }
        }
        complete
    }
}

/// Broadcasts the server's containers while a page is subscribed to its channel, until the host
/// link that owns it is dropped. One of these serves every viewer of the server.
pub async fn publish(server: Server) {
    let server_id = server.id;
    let context = Context::current().expect("sampling runs inside the application");
    publish_while_watched(
        || has_viewers(server_id),
        |latest| context.clone().scope(follow_usage(server.clone(), latest)),
        || context.clone().scope(list_linked(server.clone())),
        |sequence, containers| broadcast(server_id, sequence, containers),
    )
    .await;
}

/// The publishers this process runs for watched servers it reaches over SSH.
#[derive(Default)]
pub struct SshPublishers(tokio::sync::Mutex<HashMap<u64, SshPublisher>>);

impl SshPublishers {
    /// The servers being published from this process.
    pub async fn servers(&self) -> Vec<u64> {
        let mut servers: Vec<u64> = self.0.lock().await.keys().copied().collect();
        servers.sort_unstable();
        servers
    }
}

struct SshPublisher {
    task: AbortOnDropHandle<()>,
    /// Keeps a second web process from sampling the same server.
    lock: Lock,
}

/// Server-process tick. A host link publishes its own server; this does it for watched servers
/// that have none, and stops when the last viewer leaves or a link takes over.
pub async fn publish_over_ssh() -> laravel::Result<()> {
    let publishers = laravel::resolve::<SshPublishers>().await?;
    // No answer from Reverb says nothing about the viewers, so running publishers are left alone.
    let Some(watched) = watched_servers().await else {
        return Ok(());
    };
    let registry = laravel::resolve::<AgentRegistry>().await?;
    let mut wanted = HashMap::new();
    if !watched.is_empty() {
        for server in Server::query().filter(Server::id.is_in(watched)).get().await? {
            if !registry.is_connected(server.id) && route(&server) == Ok(Route::Ssh) {
                wanted.insert(server.id, server);
            }
        }
    }

    let mut running = publishers.0.lock().await;
    let ids: Vec<u64> = running.keys().copied().collect();
    for id in ids {
        let publisher = &running[&id];
        if wanted.contains_key(&id) && !publisher.task.is_finished() && publisher.lock.refresh().await? {
            wanted.remove(&id);
        } else if let Some(publisher) = running.remove(&id) {
            drop(publisher.task);
            publisher.lock.release().await?;
        }
    }
    let context = Context::current().expect("ticks run inside the application");
    for (id, server) in wanted {
        let lock = cache::lock(&format!("servers.{id}.containers.publisher"), 10.seconds())?;
        if lock.acquire().await? {
            let task = tokio::spawn(context.clone().scope(publish_ssh(server)));
            let task = AbortOnDropHandle::new(task);
            running.insert(id, SshPublisher { task, lock });
        }
    }
    Ok(())
}

/// One SSH connection shared by the listing and the stats streams, replaced after a failure.
struct SshLink {
    server: Server,
    executor: Mutex<Option<ServerExecutor>>,
}

impl SshLink {
    fn executor(&self) -> Result<ServerExecutor, String> {
        let mut current = self.executor.lock().unwrap_or_else(|e| e.into_inner());
        if current.is_none() {
            *current = Some(ServerExecutor::new(&self.server)?);
        }
        current.clone().ok_or_else(|| "The server has no route".into())
    }

    fn reset(&self) {
        *self.executor.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

async fn publish_ssh(server: Server) {
    let server_id = server.id;
    let context = Context::current().expect("sampling runs inside the application");
    let link = Arc::new(SshLink {
        server,
        executor: Mutex::default(),
    });
    let usage = host_usage::publish(link.server.clone());
    let containers = publish_while_watched(
        || has_viewers(server_id),
        |latest| {
            let link = link.clone();
            context.clone().scope(async move {
                match link.executor() {
                    Ok(executor) => {
                        if let Err(error) = follow_ssh(&executor, latest).await {
                            tracing::debug!(server_id, %error, "Container stats stopped");
                        }
                    }
                    Err(error) => tracing::debug!(server_id, %error, "Container stats stopped"),
                }
            })
        },
        || {
            let link = link.clone();
            context.clone().scope(async move {
                let listed = match link.executor() {
                    Ok(executor) => list(&executor).await,
                    Err(error) => Err(error),
                };
                match listed {
                    Ok(containers) => Some(containers),
                    Err(error) => {
                        tracing::debug!(server_id, %error, "Could not list containers");
                        link.reset();
                        // Each attempt opens an SSH connection, so a failing server is not hammered.
                        sleep(SSH_RETRY_PAUSE).await;
                        None
                    }
                }
            })
        },
        |sequence, containers| broadcast(server_id, sequence, containers),
    );
    tokio::join!(containers, usage);
}

fn linked_executor(mut server: Server) -> Result<ServerExecutor, String> {
    // The link is up for as long as this runs, so the copy loaded at connect time is not stale.
    server.last_heartbeat_at = Some(laravel::now().into());
    ServerExecutor::new(&server)
}

async fn list_linked(server: Server) -> Option<Vec<LiveContainer>> {
    let server_id = server.id;
    let listed = match linked_executor(server) {
        Ok(executor) => list(&executor).await,
        Err(error) => Err(error),
    };
    listed
        .inspect_err(|error| tracing::debug!(server_id, %error, "Could not list containers"))
        .ok()
}

/// Feeds `latest` until the source ends; the publisher starts it again.
async fn follow_usage(server: Server, latest: Arc<Latest>) {
    let server_id = server.id;
    let followed = match linked_executor(server) {
        Ok(executor) => match executor.route() {
            Route::Grpc => follow_socket(&executor, &latest).await,
            Route::Ssh => follow_ssh(&executor, latest).await,
        },
        Err(error) => Err(error),
    };
    if let Err(error) = followed {
        tracing::debug!(server_id, %error, "Container stats stopped");
    }
}

/// The host follows Docker's stats stream; dropping this future closes it there too.
async fn follow_socket(executor: &ServerExecutor, latest: &Latest) -> Result<(), String> {
    let mut client = executor.grpc_client().await.ok_or("The host link is gone")?;
    let request = StreamStatsRequest {
        stream: true,
        ..Default::default()
    };
    let response = client.stream_container_stats(request).await;
    let mut frames = response.map_err(|status| status.message().to_string())?.into_inner();
    while let Some(frame) = frames.message().await.map_err(|status| status.message().to_string())? {
        if let Some(stat) = parse_stats_line(&frame.json_line) {
            latest.record(stat);
        }
    }
    Ok(())
}

async fn follow_ssh(executor: &ServerExecutor, latest: Arc<Latest>) -> Result<(), String> {
    let followed = match executor.docker_api_over_ssh().await {
        Ok(api) => container_usage::follow(api, move |stat| latest.record(stat)).await,
        Err(error) => Err(error),
    };
    // Each attempt opens an SSH connection, so a refused one is not retried at once.
    sleep(SSH_RETRY_PAUSE).await;
    followed
}

/// Publishes when usage or the container list changes, at most every `PUBLISH_GAP`. Losing the
/// last viewer, or dropping this future, drops the usage source and any listing in progress.
async fn publish_while_watched<W, F, L, P>(
    watched: impl Fn() -> W,
    follow: impl Fn(Arc<Latest>) -> F,
    list: impl Fn() -> L,
    publish: impl Fn(u64, Vec<LiveContainer>) -> P,
) where
    W: Future<Output = bool>,
    F: Future<Output = ()> + Send + 'static,
    L: Future<Output = Option<Vec<LiveContainer>>> + Send + 'static,
    P: Future<Output = ()>,
{
    let mut latest = Arc::new(Latest::default());
    let (mut source, mut listing) = (JoinSet::new(), JoinSet::new());
    let mut containers: Option<(Instant, Vec<LiveContainer>)> = None;
    let (mut since, mut list_due) = (None, Instant::now());
    let (mut check_due, mut publish_due) = (Instant::now(), Instant::now());
    let (mut changed, mut sequence) = (false, 0u64);
    loop {
        tokio::select! {
            () = sleep_until(check_due) => {
                check_due = Instant::now() + CHECK_EVERY;
                if !watched().await {
                    (source, listing) = (JoinSet::new(), JoinSet::new());
                    latest = Arc::default();
                    (containers, since, changed) = (None, None, false);
                    list_due = Instant::now();
                    check_due = Instant::now() + IDLE_PAUSE;
                    continue;
                }
                since.get_or_insert_with(Instant::now);
                while source.try_join_next().is_some() {}
                if source.is_empty() {
                    source.spawn(follow(latest.clone()));
                }
                if listing.is_empty() && Instant::now() >= list_due {
                    list_due = Instant::now() + LIST_EVERY;
                    listing.spawn(list());
                }
            }
            Some(listed) = listing.join_next() => {
                if let Ok(Some(listed)) = listed {
                    containers = Some((Instant::now(), listed));
                    changed = true;
                }
            }
            () = latest.changed.notified() => changed = true,
            () = sleep_until(publish_due), if changed => {
                // An old list would keep a page from falling back to polling.
                let Some((_, listed)) = containers.as_ref().filter(|(at, _)| at.elapsed() < LIST_STALE_AFTER) else {
                    changed = false;
                    continue;
                };
                let mut sampled = listed.clone();
                let complete = latest.apply(&mut sampled);
                // The first samples take a moment; publishing before them would blank the page's figures.
                if !complete && since.is_some_and(|since| since.elapsed() < WARM_UP) {
                    // The next sample or listing tries again.
                    changed = false;
                    continue;
                }
                sequence += 1;
                (changed, publish_due) = (false, Instant::now() + PUBLISH_GAP);
                publish(sequence, sampled).await;
            }
        }
    }
}

/// Asks Reverb whether anyone is subscribed to the server's channel. Without Reverb there is no
/// one to push to, and pages poll instead.
pub async fn has_viewers(server_id: u64) -> bool {
    ask_reverb::<ChannelInfo>(&format!("/channels/private-servers.{server_id}"), None)
        .await
        .is_some_and(|channel| channel.occupied)
}

/// The servers whose channels have subscribers; `None` when Reverb cannot say.
async fn watched_servers() -> Option<Vec<u64>> {
    let occupied: OccupiedChannels = ask_reverb("/channels", Some(("filter_by_prefix", SERVER_CHANNELS))).await?;
    let id = |channel: &String| channel.strip_prefix(SERVER_CHANNELS)?.parse().ok();
    Some(occupied.channels.keys().filter_map(id).collect())
}

/// A signed request to Reverb's HTTP API.
async fn ask_reverb<T: serde::de::DeserializeOwned>(path: &str, filter: Option<(&str, &str)>) -> Option<T> {
    let config = laravel::config();
    let broadcasting = config.section::<Broadcasting>();
    let Some(ConnectionConfig::Reverb(reverb)) = broadcasting.connections.get(&broadcasting.default) else {
        return None;
    };

    let path = format!("/apps/{}{path}", reverb.app_id);
    let timestamp = laravel::now().timestamp().as_second().to_string();
    // The signature covers the parameters in name order, which `filter_by_prefix` keeps.
    let mut query = vec![
        ("auth_key", reverb.key.as_str()),
        ("auth_timestamp", timestamp.as_str()),
        ("auth_version", "1.0"),
    ];
    query.extend(filter);
    let canonical: Vec<String> = query.iter().map(|(name, value)| format!("{name}={value}")).collect();
    let signature = sign(&reverb.secret, &format!("GET\n{path}\n{}", canonical.join("&")));
    query.push(("auth_signature", signature.as_str()));
    let response = http::get(format!("{}{path}", reverb.endpoint.trim_end_matches('/')))
        .query(query)
        .timeout(VIEWER_CHECK_TIMEOUT)
        .await;

    response
        .and_then(|response| response.json::<T>())
        .inspect_err(|error| tracing::debug!(%path, %error, "Could not ask Reverb for viewers"))
        .ok()
}

/// The Pusher protocol's request signature: HMAC-SHA256 as lowercase hex.
fn sign(secret: &str, message: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("HMAC accepts keys of any length");
    mac.update(message.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn broadcast(server_id: u64, sequence: u64, containers: Vec<LiveContainer>) {
    // An empty sample is still sent, so removed containers disappear from open pages.
    let mut chunks: Vec<&[LiveContainer]> = containers.chunks(CONTAINERS_PER_EVENT).collect();
    if chunks.is_empty() {
        chunks.push(&[]);
    }

    let parts = chunks.len();
    for (part, chunk) in chunks.into_iter().enumerate() {
        let result = ContainersSampled {
            server_id,
            sequence,
            part,
            parts,
            containers: chunk.to_vec(),
        }
        .dispatch()
        .await;
        if let Err(error) = result {
            tracing::debug!(server_id, %error, "Could not broadcast containers");
        }
    }
}

#[cfg(test)]
#[path = "containers_test.rs"]
mod tests;
