use std::net::Ipv4Addr;

use crate::config::agent::Agent;
use crate::config::servers::Servers;
use crate::models::Server;

/// A routable IPv4 literal: no loopback, unspecified, private, link-local or other reserved range.
pub fn public_ipv4(value: &str) -> Option<Ipv4Addr> {
    let ip: Ipv4Addr = value.trim().parse().ok()?;
    let reserved = ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.octets()[0] == 0;
    (!reserved).then_some(ip)
}

/// The host of a URL (or bare `host[:port]`), without scheme, credentials, port or path.
fn url_host(url: &str) -> &str {
    let rest = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    host.split(':').next().unwrap_or_default()
}

/// Picks the panel's public IPv4 from an explicit address first, then the first URL whose host is one.
pub fn resolve_panel_ip(explicit: Option<&str>, urls: &[Option<&str>]) -> Option<Ipv4Addr> {
    explicit
        .and_then(public_ipv4)
        .or_else(|| urls.iter().flatten().find_map(|url| public_ipv4(url_host(url))))
}

/// The panel's public IPv4 from `OPENOXIDE_PUBLIC_IP`, `OPENOXIDE_PUBLIC_URL` or `APP_URL`.
pub fn panel_public_ip() -> Option<Ipv4Addr> {
    let config = laravel::config();
    let explicit = config.section::<Servers>().public_ip.clone();
    let public_url = config.section::<Agent>().public_url.clone();
    resolve_panel_ip(
        explicit.as_deref(),
        &[public_url.as_deref(), Some(config.app.url.as_str())],
    )
}

/// The IPv4 a domain must point at to reach the server; the panel's for a server on the panel's own machine.
pub fn server_public_ip(server: &Server) -> Option<Ipv4Addr> {
    public_ipv4(&server.host).or_else(|| is_panel_machine(server).then(panel_public_ip).flatten())
}

fn is_panel_machine(server: &Server) -> bool {
    let host = server.host.trim();
    server.is_local == Some(true)
        || host.eq_ignore_ascii_case("host.docker.internal")
        || host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<Ipv4Addr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
}
