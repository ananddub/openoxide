//! Live view of the panel's containers on a server: state, start time and `docker stats` usage.
//! Nothing here is stored; samples are pushed over Echo or returned to a polling page.

use std::collections::HashMap;
use std::time::Duration;

use hmac::{Hmac, Mac};
use laravel::config::broadcasting::{Broadcasting, ConnectionConfig};
use laravel::http::client as http;
use os::exec::ExecError;
use serde::{Deserialize, Serialize};
use sha2::Sha256;

use crate::events::ContainersSampled;
use crate::models::Server;
use crate::services::agent::grpc::parse_stats_line;
use crate::services::server_executor::ServerExecutor;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
const SAMPLE_PAUSE: Duration = Duration::from_secs(2);
const IDLE_PAUSE: Duration = Duration::from_secs(5);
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

impl LiveContainer {
    /// Reads one `docker inspect` line, ignoring containers the panel does not manage.
    pub fn parse(line: &str) -> Option<Self> {
        let [name, working_dir, service, state, started_at, memory] =
            line.trim().split('|').collect::<Vec<_>>().try_into().ok()?;
        let name = name.trim_start_matches('/');
        // The working directory label still matches when the compose file sets its own project name.
        let service_id = name
            .strip_prefix("openoxide-svc-")
            .or_else(|| {
                // A stack built from a repository works in a subdirectory of its own.
                working_dir.strip_prefix("/opt/openoxide/compose/")?.split('/').next()
            })?
            .parse()
            .ok()?;

        Some(Self {
            service_id,
            name: name.to_string(),
            // A stack task's service is named `{stack}_{service}`.
            service: (!service.is_empty()).then(|| {
                let prefix = format!("{service_id}_");
                service.strip_prefix(&prefix).unwrap_or(service).to_string()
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

pub async fn sample(executor: &ServerExecutor) -> Result<Vec<LiveContainer>, String> {
    match sample_once(executor).await {
        // A redeploy can remove a container between listing it and inspecting it.
        Err(error) if error.contains("No such container") => sample_once(executor).await,
        result => result,
    }
}

async fn sample_once(executor: &ServerExecutor) -> Result<Vec<LiveContainer>, String> {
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
    let mut sampled: Vec<LiveContainer> = inspect.stdout.lines().filter_map(LiveContainer::parse).collect();

    let mut running = sampled
        .iter()
        .filter(|container| container.state == "running")
        .map(|container| container.name.clone());
    let Some(first) = running.next() else {
        return Ok(sampled);
    };

    let stats = containers.stats(first).containers(running).no_stream();
    let usage: HashMap<String, (f64, u64)> = stats
        .run()
        .await
        .map_err(failed)?
        .stdout
        .lines()
        .filter_map(parse_stats_line)
        .map(|stat| (stat.name, (stat.cpu_percent, stat.mem_used)))
        .collect();
    for container in &mut sampled {
        if let Some(&(cpu_percent, mem_used)) = usage.get(&container.name) {
            container.cpu_percent = Some(cpu_percent);
            container.mem_used = Some(mem_used);
        }
    }

    Ok(sampled)
}

/// Samples the server and broadcasts the result while a page is subscribed to its channel, until
/// the host link that owns it is dropped.
pub async fn publish(mut server: Server) {
    let mut sequence = 0u64;
    loop {
        if !has_viewers(server.id).await {
            tokio::time::sleep(IDLE_PAUSE).await;
            continue;
        }
        // The link is up for as long as this runs, so the copy loaded at connect time is not stale.
        server.last_heartbeat_at = Some(laravel::now().into());
        match ServerExecutor::new(&server) {
            Ok(executor) => match sample(&executor).await {
                Ok(containers) => broadcast(server.id, sequence, &containers).await,
                Err(error) => tracing::debug!(server_id = server.id, %error, "Could not sample containers"),
            },
            Err(error) => tracing::debug!(server_id = server.id, %error, "Could not sample containers"),
        }
        sequence += 1;
        tokio::time::sleep(SAMPLE_PAUSE).await;
    }
}

/// Asks Reverb whether anyone is subscribed to the server's channel. Without Reverb there is no
/// one to push to, and pages poll instead.
pub async fn has_viewers(server_id: u64) -> bool {
    let config = laravel::config();
    let broadcasting = config.section::<Broadcasting>();
    let Some(ConnectionConfig::Reverb(reverb)) = broadcasting.connections.get(&broadcasting.default) else {
        return false;
    };

    let path = format!("/apps/{}/channels/private-servers.{server_id}", reverb.app_id);
    let timestamp = laravel::now().timestamp().as_second().to_string();
    let canonical = format!("auth_key={}&auth_timestamp={timestamp}&auth_version=1.0", reverb.key);
    let signature = sign(&reverb.secret, &format!("GET\n{path}\n{canonical}"));
    let response = http::get(format!("{}{path}", reverb.endpoint.trim_end_matches('/')))
        .query([
            ("auth_key", reverb.key.as_str()),
            ("auth_timestamp", timestamp.as_str()),
            ("auth_version", "1.0"),
            ("auth_signature", signature.as_str()),
        ])
        .timeout(VIEWER_CHECK_TIMEOUT)
        .await;

    match response.and_then(|response| response.json::<ChannelInfo>()) {
        Ok(channel) => channel.occupied,
        Err(error) => {
            tracing::debug!(server_id, %error, "Could not ask Reverb for viewers");
            false
        }
    }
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

async fn broadcast(server_id: u64, sequence: u64, containers: &[LiveContainer]) {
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
