//! Finds which services of a project talk to each other by reading what their environment variables
//! point at. Values are only inspected in memory: an edge carries the variable's name, never its value.

use std::collections::{BTreeMap, HashSet};

use serde::Serialize;

use crate::models::{Environment, Server, Service, ServiceDomain, ServicePort};
use crate::services::deploy::{compose_service_names, merge_env};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    Internal,
    CrossVps,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Edge {
    pub source_service_id: u64,
    pub target_service_id: u64,
    pub source_server_id: Option<u64>,
    pub target_server_id: Option<u64>,
    pub env_key: String,
    pub kind: EdgeKind,
    pub protocol: Option<String>,
    pub port: Option<u16>,
}

/// Everything about one service that a hostname in an environment variable can resolve to.
#[derive(Clone, Debug, Default)]
pub struct Endpoint {
    pub id: u64,
    pub name: String,
    pub server_id: Option<u64>,
    /// The environment the service runs with, shared variables included.
    pub env: String,
    /// Services a compose stack declares; each answers to its own hostname.
    pub container_names: Vec<String>,
    pub domains: Vec<String>,
    pub ports: Vec<u16>,
}

/// How a server can be reached from outside its own Docker network.
#[derive(Clone, Debug, Default)]
pub struct Address {
    pub server_id: u64,
    pub hosts: Vec<String>,
}

const LOOPBACK: [&str; 3] = ["localhost", "127.0.0.1", "host.docker.internal"];
const HOST_SUFFIXES: [&str; 8] = [
    "HOST", "HOSTNAME", "ADDR", "ADDRESS", "SERVER", "ENDPOINT", "URL", "URI",
];

/// The edges between this project's services, found per environment because variables never cross one.
pub async fn project_edges(
    services: &[Service],
    servers: &[Server],
    environments: &[Environment],
) -> laravel::Result<Vec<Edge>> {
    let service_ids: Vec<_> = services.iter().map(|service| service.id).collect();
    let (domains, ports) = tokio::try_join!(
        ServiceDomain::query()
            .filter(ServiceDomain::service_id.is_in(service_ids.clone()))
            .get(),
        ServicePort::query()
            .filter(ServicePort::service_id.is_in(service_ids))
            .get(),
    )?;
    let production = environments.iter().find(|environment| environment.name == "production");
    let shared_env = |service: &Service| {
        let id = service.environment_id.or(production.map(|environment| environment.id));
        environments
            .iter()
            .find(|environment| Some(environment.id) == id)
            .and_then(|environment| environment.env_vars_encrypted.as_ref())
            .map(|vars| vars.as_str())
    };

    let mut endpoints: BTreeMap<Option<u64>, Vec<Endpoint>> = BTreeMap::new();
    for service in services {
        let mut ports: Vec<u16> = ports
            .iter()
            .filter(|port| port.service_id == service.id)
            .map(|port| port.published_port)
            .chain(service.external_port)
            .filter_map(|port| u16::try_from(port).ok())
            .collect();
        ports.sort_unstable();
        ports.dedup();
        endpoints
            .entry(service.environment_id.or(production.map(|environment| environment.id)))
            .or_default()
            .push(Endpoint {
                id: service.id,
                name: service.name.clone(),
                server_id: service.server_id,
                env: merge_env(
                    shared_env(service),
                    service.env_vars_encrypted.as_ref().map(|vars| vars.as_str()),
                ),
                container_names: service
                    .compose_yaml
                    .as_deref()
                    .map(compose_service_names)
                    .unwrap_or_default(),
                domains: domains
                    .iter()
                    .filter(|domain| domain.service_id == service.id)
                    .map(|domain| domain.host.clone())
                    .chain(service.domain.clone())
                    .collect(),
                ports,
            });
    }
    let addresses: Vec<Address> = servers
        .iter()
        .map(|server| Address {
            server_id: server.id,
            hosts: std::iter::once(server.host.clone())
                .chain(server.public_ip.clone())
                .collect(),
        })
        .collect();

    Ok(endpoints
        .values()
        .flat_map(|group| detect_edges(group, &addresses))
        .collect())
}

pub fn detect_edges(endpoints: &[Endpoint], addresses: &[Address]) -> Vec<Edge> {
    let mut edges = Vec::new();
    let mut seen = HashSet::new();
    for source in endpoints {
        let vars = parse_env(&source.env);
        for (key, value) in &vars {
            for reference in references(value, key, &vars) {
                for target in endpoints.iter().filter(|target| target.id != source.id) {
                    let Some(port) = resolve(&reference, source, target, addresses) else {
                        continue;
                    };
                    if !seen.insert((source.id, target.id, key.clone())) {
                        continue;
                    }
                    edges.push(Edge {
                        source_service_id: source.id,
                        target_service_id: target.id,
                        source_server_id: source.server_id,
                        target_server_id: target.server_id,
                        env_key: key.clone(),
                        kind: if source.server_id == target.server_id {
                            EdgeKind::Internal
                        } else {
                            EdgeKind::CrossVps
                        },
                        protocol: reference.scheme.as_deref().map(protocol_name),
                        port: port.or(reference.port),
                    });
                }
            }
        }
    }
    edges
}

#[derive(Debug)]
struct Reference {
    scheme: Option<String>,
    host: String,
    port: Option<u16>,
    /// A `${{ service.VAR }}` reference names its service outright.
    service: bool,
}

/// `Some(port)` when the reference points at `target`; the inner port is one the match itself found.
fn resolve(reference: &Reference, source: &Endpoint, target: &Endpoint, addresses: &[Address]) -> Option<Option<u16>> {
    let host = reference.host.as_str();
    if reference.service {
        return names(target).any(|name| name == host).then_some(None);
    }
    if names(target).any(|name| name == host) || target.domains.iter().any(|domain| domain.eq_ignore_ascii_case(host)) {
        return Some(None);
    }
    // An address alone is ambiguous on a shared host, so the port has to be one the target publishes.
    let port = reference.port?;
    if !target.ports.contains(&port) {
        return None;
    }
    let on_target_server = |server_id: Option<u64>| {
        server_id.is_some_and(|id| {
            addresses
                .iter()
                .any(|a| a.server_id == id && a.hosts.iter().any(|h| h.eq_ignore_ascii_case(host)))
        })
    };
    let loopback = LOOPBACK.contains(&host) && source.server_id == target.server_id;
    (loopback || on_target_server(target.server_id)).then_some(Some(port))
}

fn names(endpoint: &Endpoint) -> impl Iterator<Item = String> + '_ {
    std::iter::once(slug(&endpoint.name))
        .chain(std::iter::once(format!("openoxide-svc-{}", endpoint.id)))
        .chain(endpoint.container_names.iter().map(|name| name.to_ascii_lowercase()))
}

fn slug(name: &str) -> String {
    name.trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn protocol_name(scheme: &str) -> String {
    match scheme.to_ascii_lowercase().as_str() {
        "postgresql" | "postgres" => "postgres",
        "rediss" | "redis" => "redis",
        "mongodb+srv" | "mongodb" => "mongodb",
        "mariadb" | "mysql" => "mysql",
        "amqps" | "amqp" => "amqp",
        other => return other.to_string(),
    }
    .to_string()
}

fn parse_env(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let line = line.strip_prefix("export ").unwrap_or(line);
            if line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            let key = key.trim();
            let valid = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            valid.then(|| (key.to_string(), value.trim().trim_matches(['"', '\'']).to_string()))
        })
        .collect()
}

fn references(value: &str, key: &str, vars: &BTreeMap<String, String>) -> Vec<Reference> {
    let mut found = Vec::new();

    let mut rest = value;
    while let Some(start) = rest.find("${{") {
        let after = &rest[start + 3..];
        let Some(end) = after.find("}}") else { break };
        let inner = after[..end].trim();
        if let Some((service, _)) = inner.split_once('.')
            && service != "vault"
        {
            found.push(Reference {
                scheme: None,
                host: service.to_ascii_lowercase(),
                port: None,
                service: true,
            });
        }
        rest = &after[end + 2..];
    }

    let mut urls = false;
    for (index, _) in value.match_indices("://") {
        urls = true;
        let scheme_start = value[..index]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)))
            .map_or(0, |i| i + 1);
        let authority = value[index + 3..]
            .split(|c: char| "/?#, \t".contains(c))
            .next()
            .unwrap_or_default();
        let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
        if let Some((host, port)) = host_and_port(authority) {
            found.push(Reference {
                scheme: Some(value[scheme_start..index].to_string()),
                host,
                port,
                service: false,
            });
        }
    }

    let upper = key.to_ascii_uppercase();
    if !urls
        && !value.contains("${{")
        && HOST_SUFFIXES.iter().any(|suffix| upper.ends_with(suffix))
        && let Some((host, mut port)) = host_and_port(value)
    {
        if port.is_none()
            && let Some(stem) = HOST_SUFFIXES.iter().find_map(|suffix| upper.strip_suffix(suffix))
        {
            port = vars.get(&format!("{stem}PORT")).and_then(|p| p.trim().parse().ok());
        }
        found.push(Reference {
            scheme: None,
            host,
            port,
            service: false,
        });
    }
    found
}

fn host_and_port(authority: &str) -> Option<(String, Option<u16>)> {
    let authority = authority.trim();
    if authority.is_empty() || authority.starts_with('[') || authority.contains(['{', '$', ' ']) {
        return None;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port.parse::<u16>().ok()?)),
        None => (authority, None),
    };
    let valid = !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    valid.then(|| (host.to_ascii_lowercase(), port))
}
