use std::net::{IpAddr, Ipv4Addr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use laravel::http::client;
use laravel::model::update;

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
        || is_shared_or_reserved(ip);
    (!reserved).then_some(ip)
}

/// Ranges std does not classify but that are never routable to a server: this-network, carrier-grade
/// NAT (100.64/10), IETF/documentation/benchmark blocks and the reserved class E (240/4).
fn is_shared_or_reserved(ip: Ipv4Addr) -> bool {
    matches!(
        ip.octets(),
        [0 | 240..=255, ..]
            | [100, 64..=127, ..]
            | [198, 18..=19, ..]
            | [192, 0, 0 | 2, _]
            | [198, 51, 100, _]
            | [203, 0, 113, _]
    )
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

/// The IPv4 a domain must point at to reach the server: the stored one, its host, or the panel's for the panel's own machine.
pub fn server_public_ip(server: &Server) -> Option<Ipv4Addr> {
    server
        .public_ip
        .as_deref()
        .and_then(public_ipv4)
        .or_else(|| public_ipv4(&server.host))
        .or_else(|| is_panel_machine(server).then(panel_public_ip).flatten())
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

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(2);
const LOOKUP_RETRY: Duration = Duration::from_secs(600);
const LOOKUP_SERVICES: [&str; 2] = ["https://api.ipify.org", "https://checkip.amazonaws.com"];

static LAST_LOOKUP: Mutex<Option<Instant>> = Mutex::new(None);

/// Asks an external service for this machine's public IPv4; non-fatal, and tried at most every ten minutes.
async fn lookup_public_ip() -> Option<Ipv4Addr> {
    {
        let mut last = LAST_LOOKUP.lock().ok()?;
        if last.is_some_and(|at| at.elapsed() < LOOKUP_RETRY) {
            return None;
        }
        *last = Some(Instant::now());
    }
    for url in LOOKUP_SERVICES {
        let response = client::get(url).timeout(LOOKUP_TIMEOUT).await;
        if let Ok(response) = response
            && response.successful()
            && let Some(ip) = public_ipv4(&response.text())
        {
            return Some(ip);
        }
    }
    None
}

/// The first public IPv4 a hostname resolves to.
async fn resolve_public_ip(host: &str) -> Option<Ipv4Addr> {
    let addresses = tokio::time::timeout(LOOKUP_TIMEOUT, tokio::net::lookup_host((host, 80)))
        .await
        .ok()?
        .ok()?;
    addresses
        .filter_map(|address| match address.ip() {
            IpAddr::V4(ip) => public_ipv4(&ip.to_string()),
            IpAddr::V6(_) => None,
        })
        .next()
}

/// Detects the public IPv4 of a server: its own host, else the panel's (local), else DNS, else an outside lookup.
pub async fn detect(host: &str, is_local: bool) -> Option<Ipv4Addr> {
    if let Some(ip) = public_ipv4(host) {
        return Some(ip);
    }
    if is_local {
        if let Some(ip) = panel_public_ip() {
            return Some(ip);
        }
        let app_url = laravel::config().app.url.clone();
        if let Some(ip) = resolve_public_ip(url_host(&app_url)).await {
            return Some(ip);
        }
        return lookup_public_ip().await;
    }
    resolve_public_ip(host).await
}

/// Stores the detected public IPv4 on a server that has none; never fails the caller.
pub async fn ensure_stored(server: &mut Server) {
    if server.public_ip.as_deref().and_then(public_ipv4).is_some() {
        return;
    }
    let Some(ip) = detect(&server.host, is_panel_machine(server)).await else {
        return;
    };
    if let Err(error) = update!(server {
        public_ip: Some(ip.to_string()),
    })
    .await
    {
        tracing::warn!(%error, "could not store the server public IP");
    }
}
