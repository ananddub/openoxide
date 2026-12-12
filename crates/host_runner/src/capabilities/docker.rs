use super::{exec::Policy, http};
use os::docker::DockerCli;
use os::docker::handles::containers::ContainerSocketExecStream;
use std::path::Path;
use std::time::{Duration, Instant};
use wasm_monitor::docker_stats::{Container, decode};

pub fn list(
    policy: &Policy,
    include_stopped: bool,
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
) -> Result<(String, Vec<Container>), String> {
    let path = if include_stopped {
        "/containers/json?all=true"
    } else {
        "/containers/json"
    };
    let mut error = "no Docker socket is configured".to_string();
    for socket in &policy.unix_sockets {
        let Some(socket) = socket.to_str() else {
            continue;
        };
        if cancelled() || Instant::now() >= deadline {
            break;
        }
        match get(policy, socket, path.to_string(), deadline, cancelled) {
            Ok((head, body, truncated)) => return Ok((socket.into(), decode(head.status, truncated, &body)?)),
            Err(reason) => error = reason,
        }
    }
    Err(error)
}

/// Opens an interactive `shell` in `container` through the first configured socket that exists.
pub async fn exec_shell(
    policy: &Policy,
    container: &str,
    shell: &str,
    cols: u16,
    rows: u16,
) -> Result<ContainerSocketExecStream, String> {
    let socket = policy
        .unix_sockets
        .iter()
        .find(|socket| Path::new(socket).exists())
        .and_then(|socket| socket.to_str())
        .ok_or("no Docker socket is available")?;
    let cli = DockerCli::new_local();
    let containers = cli.containers();
    let open = containers
        .socket_stream(container)
        .socket_path(socket)
        .cmd([shell])
        .size(cols, rows)
        .connect();
    tokio::time::timeout(Duration::from_secs(10), open)
        .await
        .map_err(|_| "Docker did not start the shell in time".to_string())?
        .map_err(|e| e.to_string())
}

/// Whether `ids` (names or id prefixes) picks this container.
pub fn selected(container: &Container, ids: &[String]) -> bool {
    ids.iter().any(|id| {
        (!id.is_empty() && container.id.starts_with(id))
            || container.names.iter().any(|name| name.trim_start_matches('/') == id)
    })
}

pub fn stats(
    policy: &Policy,
    socket: &str,
    container: &Container,
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<String>, String> {
    let (head, body, truncated) = get(policy, socket, container.stats_path()?, deadline, cancelled)?;
    container.stats_line(head.status, truncated, &body)
}

fn get(
    policy: &Policy,
    socket: &str,
    path: String,
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
) -> Result<(http::Head, Vec<u8>, bool), String> {
    if cancelled() || Instant::now() >= deadline {
        return Err("Docker stats request cancelled or timed out".into());
    }
    let request = http::HttpRequest {
        socket: Some(socket.into()),
        host: None,
        method: "GET".into(),
        path,
        headers: Default::default(),
        body: None,
        timeout_ms: Some(Duration::from_secs(3).as_millis() as u64),
    };
    http::request_body(policy, &request, deadline, cancelled)
}
