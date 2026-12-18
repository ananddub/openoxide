//! Plain data shared by the gRPC session, the proxy service and the panel UI.

use platform::utils::traefik::static_config::{AccessLog, StaticConfig};
use serde::{Deserialize, Serialize};

pub const TRAEFIK_CONTAINER: &str = "openoxide-traefik";
pub const TRAEFIK_NETWORK: &str = "openoxide";
/// Attachable overlay shared by Swarm workloads that Traefik routes to. The legacy `openoxide`
/// bridge above is a different network and is never touched by Swarm setup.
pub const SWARM_NETWORK: &str = "openoxide-swarm";
/// Encrypted overlay that only the panel and its database share; not attachable.
pub const SWARM_INTERNAL_NETWORK: &str = "openoxide-internal";
pub const TRAEFIK_IMAGE: &str = "traefik:v3";
pub const TRAEFIK_HOST_DIR: &str = "/var/lib/openoxide/traefik";
/// Where `TRAEFIK_HOST_DIR` is mounted inside the Traefik container.
pub const TRAEFIK_CONTAINER_DIR: &str = "/etc/traefik";
/// The access log as the host and panel see it; `ACCESS_LOG` writes it from inside the container.
pub const TRAEFIK_ACCESS_LOG: &str = "/var/lib/openoxide/traefik/logs/access.log";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Metrics {
    pub cpu_percent: f64,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    pub load1: f64,
    pub uptime_seconds: u64,
    pub net_rx: u64,
    pub net_tx: u64,
    pub containers_running: u32,
}

/// One usage sample of a container.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContainerStat {
    pub name: String,
    #[serde(default)]
    pub compose_project: Option<String>,
    pub cpu_percent: f64,
    pub mem_used: u64,
    pub mem_limit: u64,
}

#[derive(Clone, Debug)]
pub struct ServiceStat {
    pub service_id: u64,
    pub cpu_percent: f64,
    pub mem_used: u64,
    pub mem_limit: u64,
}

/// Parses docker sizes such as `128.5MiB`, `1.2GiB` or `512kB` into bytes.
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: f64 = number.trim().parse().ok()?;
    let factor: f64 = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "tib" => 1024.0_f64.powi(4),
        _ => return None,
    };
    (value >= 0.0).then_some((value * factor) as u64)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyRoute {
    pub container: String,
    pub image: String,
    pub state: String,
    pub rule: Option<String>,
    pub entrypoints: Option<String>,
    pub tls: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyStatusReport {
    pub status: String,
    pub image: Option<String>,
    pub started_at: Option<String>,
    pub routes: Vec<ProxyRoute>,
}

/// Renders the static Traefik v3 configuration (`traefik.yml`) from typed settings.
/// `swarm` adds the Swarm provider; without it the output is what every existing install already has.
pub fn render_traefik_config(
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    swarm: bool,
) -> String {
    static_config(
        AccessLog::JsonFile(format!("{TRAEFIK_CONTAINER_DIR}/logs/access.log")),
        acme_email,
        https_enabled,
        http_redirect,
        swarm,
    )
}

/// What this panel generated before analytics: requests went to stdout in the common format.
pub fn render_legacy_traefik_config(acme_email: Option<&str>, https_enabled: bool, http_redirect: bool) -> String {
    static_config(AccessLog::Stdout, acme_email, https_enabled, http_redirect, false)
}

fn static_config(
    access_log: AccessLog,
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    swarm: bool,
) -> String {
    let mut config = StaticConfig::new(TRAEFIK_NETWORK, format!("{TRAEFIK_CONTAINER_DIR}/dynamic"))
        .access_log(access_log)
        .https(https_enabled)
        .redirect_to_https(http_redirect)
        .lets_encrypt(acme_email, format!("{TRAEFIK_CONTAINER_DIR}/acme.json"));
    if swarm {
        config = config.swarm_provider(SWARM_NETWORK);
    }
    config.render()
}

/// Parses `docker ps --filter label=traefik.enable=true --format "{{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Labels}}"` lines.
pub fn parse_traefik_routes(output: &str) -> Vec<ProxyRoute> {
    let mut routes = Vec::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.splitn(4, '\t');
        let Some(container) = parts.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let image = parts.next().unwrap_or_default().trim().to_string();
        let state = parts.next().unwrap_or_default().trim().to_string();
        let labels = parts.next().unwrap_or_default();

        let mut rule = None;
        let mut entrypoints = None;
        let mut tls = false;

        for pair in labels.split(',') {
            let Some((k, v)) = pair.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            if key.starts_with("traefik.http.routers.") && key.ends_with(".rule") && rule.is_none() {
                rule = Some(val.to_string());
            } else if key.starts_with("traefik.http.routers.") && key.ends_with(".entrypoints") && entrypoints.is_none()
            {
                entrypoints = Some(val.to_string());
            } else if key.starts_with("traefik.http.routers.")
                && ((key.ends_with(".tls") && val == "true") || key.ends_with(".tls.certresolver"))
            {
                tls = true;
            }
        }

        routes.push(ProxyRoute {
            container: container.to_string(),
            image,
            state,
            rule,
            entrypoints,
            tls,
        });
    }
    routes
}

#[cfg(test)]
#[path = "types_test.rs"]
mod tests;
