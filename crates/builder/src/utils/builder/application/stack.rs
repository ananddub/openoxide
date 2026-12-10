use crate::utils::builder::spec::{ApplicationSpec, HealthSpec, MountKind, StructuredMiddlewareSpec};
use crate::utils::traefik::{builder::TraefikBuilder, middleware::Middleware};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub(super) struct StackFile {
    version: &'static str,
    services: BTreeMap<String, StackService>,
    networks: BTreeMap<String, ExternalNetwork>,
}

#[derive(Serialize)]
struct StackService {
    image: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    environment: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    args: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    volumes: Vec<StackMount>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ports: Vec<StackPort>,
    networks: Vec<String>,
    deploy: DeploySpec,
    #[serde(skip_serializing_if = "Option::is_none")]
    healthcheck: Option<HealthSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stop_grace_period: Option<String>,
}

#[derive(Serialize)]
struct DeploySpec {
    replicas: u32,
    resources: DeployResources,
    restart_policy: RestartPolicy,
    update_config: UpdateConfig,
    rollback_config: UpdateConfig,
    #[serde(skip_serializing_if = "Placement::is_empty")]
    placement: Placement,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    labels: Vec<String>,
}

#[derive(Serialize)]
struct DeployResources {
    #[serde(skip_serializing_if = "Limits::is_empty")]
    limits: Limits,
    #[serde(skip_serializing_if = "Limits::is_empty")]
    reservations: Limits,
}

#[derive(Serialize, Default)]
struct Limits {
    #[serde(skip_serializing_if = "Option::is_none")]
    cpus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory: Option<String>,
}

impl Limits {
    fn is_empty(&self) -> bool {
        self.cpus.is_none() && self.memory.is_none()
    }
}

#[derive(Serialize)]
struct RestartPolicy {
    condition: &'static str,
    delay: &'static str,
    max_attempts: u8,
    window: &'static str,
}

#[derive(Serialize)]
struct UpdateConfig {
    parallelism: u8,
    delay: &'static str,
    order: &'static str,
    failure_action: &'static str,
}

#[derive(Serialize, Default)]
struct Placement {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    constraints: Vec<String>,
}

impl Placement {
    fn is_empty(&self) -> bool {
        self.constraints.is_empty()
    }
}

#[derive(Serialize)]
struct ExternalNetwork {
    external: bool,
    name: String,
}

#[derive(Serialize)]
struct StackMount {
    #[serde(rename = "type")]
    kind: &'static str,
    source: String,
    target: String,
    #[serde(skip_serializing_if = "is_false")]
    read_only: bool,
}

#[derive(Serialize)]
struct StackPort {
    target: u16,
    published: u16,
    protocol: String,
    mode: String,
}

pub fn application_traefik_labels(app: &ApplicationSpec) -> Vec<String> {
    let redirect_names: Vec<String> = app
        .redirects
        .iter()
        .map(|redirect| format!("{}-redirect-{}", app.app_name, redirect.key))
        .collect();
    let basic_auth_name = (!app.basic_auth.is_empty()).then(|| format!("{}-basic-auth", app.app_name));
    let structured_names: Vec<String> = app
        .middlewares
        .iter()
        .map(|middleware| middleware.name().to_string())
        .collect();
    let shared_domains: Vec<crate::utils::builder::shared::traefik::SharedDomain> = app
        .domains
        .iter()
        .map(|d| crate::utils::builder::shared::traefik::SharedDomain {
            key: d.key.clone(),
            host: d.host.clone(),
            https: d.https,
            port: d.port,
            service_name: d.service_name.clone(),
            path: d.path.clone(),
            internal_path: d.internal_path.clone(),
            strip_path: d.strip_path,
            entrypoint: d.entrypoint.clone(),
            certificate_type: d.certificate_type.clone(),
            custom_cert_resolver: d.custom_cert_resolver.clone(),
            middlewares: d
                .middlewares
                .iter()
                .cloned()
                .chain(redirect_names.iter().cloned())
                .chain(basic_auth_name.iter().cloned())
                .chain(structured_names.iter().cloned())
                .collect(),
        })
        .collect();

    let traefik_network = app
        .networks
        .iter()
        .find(|network| network.as_str() == crate::utils::builder::swarm::OPENOXIDE_NETWORK)
        .or_else(|| app.networks.first())
        .map(String::as_str)
        .unwrap_or(crate::utils::builder::swarm::OPENOXIDE_NETWORK);
    let traefik_map = crate::utils::builder::shared::traefik::build_traefik_labels_for_network(
        &app.app_name,
        &shared_domains,
        traefik_network,
    );
    let mut traefik_labels = reconcile_labels(traefik_map.into_values().flatten());
    let mut typed_middlewares = app
        .redirects
        .iter()
        .zip(redirect_names)
        .map(|(redirect, name)| Middleware::RedirectRegex {
            name,
            regex: redirect.regex.clone(),
            replacement: redirect.replacement.clone(),
            permanent: redirect.permanent,
        })
        .collect::<Vec<_>>();
    if let Some(name) = basic_auth_name {
        typed_middlewares.push(Middleware::BasicAuth {
            name,
            users: app
                .basic_auth
                .iter()
                .map(|entry| (entry.username.clone(), entry.password_hash.clone()))
                .collect(),
        });
    }
    for middleware in &app.middlewares {
        typed_middlewares.push(match middleware {
            StructuredMiddlewareSpec::Compress { name } => Middleware::Compress { name: name.clone() },
            StructuredMiddlewareSpec::Headers { name, headers } => Middleware::RequestHeaders {
                name: name.clone(),
                headers: headers.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            },
            StructuredMiddlewareSpec::RateLimit { name, average, burst } => Middleware::RateLimit {
                name: name.clone(),
                average: *average,
                burst: *burst,
            },
            StructuredMiddlewareSpec::IpAllowList { name, source_ranges } => Middleware::IpAllowList {
                name: name.clone(),
                source_ranges: source_ranges.clone(),
            },
        });
    }
    for middleware in typed_middlewares {
        traefik_labels.extend(TraefikBuilder::new().middleware(middleware).build());
    }
    reconcile_labels(traefik_labels)
}

pub(super) fn stack_spec(app: &ApplicationSpec) -> StackFile {
    let traefik_labels = application_traefik_labels(app);
    let mut services = BTreeMap::new();
    services.insert(
        app.app_name.clone(),
        StackService {
            image: app.image.clone(),
            environment: app.environment.clone(),
            command: app.command.clone(),
            args: app.args.clone(),
            volumes: app
                .mounts
                .iter()
                .map(|mount| StackMount {
                    kind: match mount.kind {
                        MountKind::Volume => "volume",
                        MountKind::Bind | MountKind::File => "bind",
                    },
                    source: mount.source.clone(),
                    target: mount.target.clone(),
                    read_only: mount.read_only || matches!(mount.kind, MountKind::File),
                })
                .collect(),
            ports: app
                .ports
                .iter()
                .map(|port| StackPort {
                    target: port.target,
                    published: port.published,
                    protocol: port.protocol.clone(),
                    mode: port.mode.clone(),
                })
                .collect(),
            networks: app.networks.clone(),
            deploy: DeploySpec {
                replicas: app.replicas,
                resources: DeployResources {
                    limits: Limits {
                        cpus: app.resources.cpu_limit.clone(),
                        memory: app.resources.memory_limit.clone(),
                    },
                    reservations: Limits {
                        cpus: app.resources.cpu_reservation.clone(),
                        memory: app.resources.memory_reservation.clone(),
                    },
                },
                restart_policy: RestartPolicy {
                    condition: "on-failure",
                    delay: "5s",
                    max_attempts: 3,
                    window: "120s",
                },
                update_config: UpdateConfig {
                    parallelism: 1,
                    delay: "5s",
                    order: "start-first",
                    failure_action: "rollback",
                },
                rollback_config: UpdateConfig {
                    parallelism: 1,
                    delay: "5s",
                    order: "stop-first",
                    failure_action: "pause",
                },
                placement: Placement {
                    constraints: app.placement_constraints.clone(),
                },
                labels: traefik_labels,
            },
            healthcheck: app.healthcheck.clone(),
            stop_grace_period: app.stop_grace_period.clone(),
        },
    );

    let mut networks = BTreeMap::new();
    for network in &app.networks {
        networks.insert(
            network.clone(),
            ExternalNetwork {
                external: true,
                name: network.clone(),
            },
        );
    }

    StackFile {
        version: "3.9",
        services,
        networks,
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn reconcile_labels(labels: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut unique = BTreeMap::<String, String>::new();
    for label in labels {
        let key = label.split_once('=').map_or(label.as_str(), |(key, _)| key);
        unique.insert(key.to_owned(), label);
    }
    unique.into_values().collect()
}

#[cfg(test)]
#[path = "stack_test.rs"]
pub(crate) mod tests;
