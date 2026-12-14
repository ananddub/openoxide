//! Generated tonic bindings for `openoxide.agent.v1` plus shared constants.

pub mod client;
pub mod tls;

pub mod v1 {
    tonic::include_proto!("openoxide.agent.v1");
}

pub use v1::agent_service_client::AgentServiceClient;
pub use v1::agent_service_server::{AgentService, AgentServiceServer};

/// HTTP/2 PING cadence and how long a PING may stay unanswered before the link counts as dead. Generous
/// enough for a busy link (module pushes), tight enough to notice a silently dropped NAT mapping.
pub const KEEPALIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(10);
pub const KEEPALIVE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);
/// Idle time before the kernel starts TCP keepalive probes; keeps NAT/conntrack entries warm.
pub const TCP_KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(30);

/// `TCP_NODELAY` plus kernel keepalive probes, for sockets the tonic builders never see (tunnels).
pub fn tune_tcp(stream: &tokio::net::TcpStream) {
    stream.set_nodelay(true).ok();
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(TCP_KEEPALIVE)
        .with_interval(std::time::Duration::from_secs(10));
    let _ = socket2::SockRef::from(stream).set_tcp_keepalive(&keepalive);
}

pub const PROTOCOL_VERSION: &str = "1";
/// Binaries `exec`/`ExecTask` may spawn; enforced by the host, not only the panel.
pub const EXEC_ALLOWED_PROGRAMS: [&str; 17] = [
    "docker", "git", "mkdir", "test", "tee", "tar", "unzip", "rm", "env", "nixpacks", "railpack", "pack", "rclone",
    "openssl", "install", "dd", "mv",
];
/// Module chunks are capped so heartbeats are never starved on the shared stream.
pub const MAX_CHUNK_BYTES: usize = 64 * 1024;

/// First line a `host_runner` writes after dialing the panel's tunnel listener:
/// `OXIDE-TUNNEL/1 <instance_id> <bearer token>\n`. The panel answers `OK\n`, after which the
/// roles flip: the dialing host serves `AgentService` and the panel is the HTTP/2 client.
pub const TUNNEL_MAGIC: &str = "OXIDE-TUNNEL/1";
pub const TUNNEL_ACK: &str = "OK";

pub fn tunnel_hello(instance_id: &str, token: &str) -> String {
    format!("{TUNNEL_MAGIC} {instance_id} {token}\n")
}

/// Parses a tunnel hello line into `(instance_id, token)`.
pub fn parse_tunnel_hello(line: &str) -> Option<(&str, &str)> {
    let mut parts = line.trim_end().splitn(3, ' ');
    (parts.next()? == TUNNEL_MAGIC).then_some(())?;
    let (instance, token) = (parts.next()?, parts.next()?);
    (!instance.is_empty() && !token.is_empty()).then_some((instance, token))
}

#[cfg(test)]
#[path = "lib_test.rs"]
mod tests;
