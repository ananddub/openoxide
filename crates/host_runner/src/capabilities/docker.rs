use super::{exec::Policy, http};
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
