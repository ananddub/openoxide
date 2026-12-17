//! `SwarmSettings` + a service description -> a deterministic compose `3.8` stack file.
//!
//! Output is byte-stable for equal input (declared field order, sorted maps) so redeploying
//! unchanged settings is a `stack deploy` no-op. Secret *values* never reach this module:
//! vault-backed values are referenced as external Docker secrets/configs.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use super::settings::{
    Context, ModeKind, SWARM_NETWORK, SettingsError, SwarmSettings, UpdateConfig, format_duration, is_token,
};

#[derive(Debug, Clone)]
pub enum Mount {
    Bind {
        source: String,
        target: String,
        read_only: bool,
    },
    Volume {
        name: String,
        target: String,
        read_only: bool,
    },
    /// A config-file mount, delivered as a Docker config so it exists on every node.
    Config { docker_name: String, target: String },
}

impl Mount {
    fn is_node_local(&self) -> bool {
        !matches!(self, Self::Config { .. })
    }
}

/// An external Docker secret exposed at `/run/secrets/{name}`.
#[derive(Debug, Clone)]
pub struct SecretRef {
    pub name: String,
    pub docker_name: String,
}

#[derive(Debug, Clone)]
pub struct RenderInput<'a> {
    pub service_id: i64,
    pub image: &'a str,
    /// `sha256:<64 hex>`; pins the image when known.
    pub image_digest: Option<&'a str>,
    pub replicas: u64,
    pub command: Vec<String>,
    /// Non-secret variables only.
    pub environment: BTreeMap<String, String>,
    pub secrets: Vec<SecretRef>,
    pub mounts: Vec<Mount>,
    /// Node used for data-locality pinning when settings carry none.
    pub first_deploy_node: Option<&'a str>,
    pub context: Context,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub yaml: String,
    pub warnings: Vec<String>,
    /// Parts compose cannot express (job counts, per-network driver options), for the Engine-API path.
    pub api_patch: Option<Value>,
}

pub fn stack_name(service_id: i64) -> String {
    format!("openoxide-svc-{service_id}")
}

pub fn render(input: &RenderInput, settings: &SwarmSettings) -> Result<Rendered, Vec<SettingsError>> {
    settings.validate(&input.context)?;
    let image = pinned_image(input.image, input.image_digest).map_err(|message| {
        vec![SettingsError {
            field: "image".into(),
            message,
        }]
    })?;

    let kind = settings.mode_kind();
    let mut warnings = Vec::new();
    let mut patch = serde_json::Map::new();

    let (mode, replicas) = match kind {
        ModeKind::Replicated => ("replicated", settings.effective_replicas(input.replicas)),
        ModeKind::Global => ("global", None),
        ModeKind::ReplicatedJob => ("replicated-job", job_concurrency(settings)),
        ModeKind::GlobalJob => ("global-job", None),
    };
    if let Some(job) = settings.mode.as_ref().and_then(|mode| mode.replicated_job.as_ref()) {
        patch.insert(
            "Mode".into(),
            json!({"ReplicatedJob": {"MaxConcurrent": job.max_concurrent, "TotalCompletions": job.total_completions}}),
        );
    }

    let mut placement = placement(settings);
    if placement.constraints.is_empty() {
        let has_local_mounts = input.mounts.iter().any(Mount::is_node_local);
        let node = settings.pinned_node.as_deref().or(input.first_deploy_node);
        match (node, has_local_mounts) {
            (Some(node), _) => placement.constraints.push(format!("node.hostname == {node}")),
            (None, true) => placement.constraints.push("node.role == manager".into()),
            (None, false) => {}
        }
        if has_local_mounts {
            warnings.push(
                "Volumes and bind mounts are node-local: the service is pinned to one node so its data stays reachable."
                    .into(),
            );
        }
    }

    let restart = if kind.is_job() {
        Some(RestartOut {
            condition: Some("none".into()),
            ..RestartOut::default()
        })
    } else {
        settings.restart_policy.as_ref().map(restart_out)
    };

    let mut networks = BTreeMap::new();
    let mut top_networks = BTreeMap::new();
    if !settings.detach_default_network {
        networks.insert(
            SWARM_NETWORK.to_owned(),
            NetworkOut {
                aliases: vec![stack_name(input.service_id)],
            },
        );
        top_networks.insert(
            SWARM_NETWORK.to_owned(),
            ExternalNetwork {
                external: true,
                name: SWARM_NETWORK.into(),
            },
        );
    }
    for network in settings.networks.iter().flatten() {
        let aliases: Vec<String> = sorted(network.aliases.clone());
        networks.insert(network.target.clone(), NetworkOut { aliases });
        top_networks.insert(
            network.target.clone(),
            ExternalNetwork {
                external: true,
                name: network.target.clone(),
            },
        );
        if !network.driver_opts.is_empty() {
            warnings.push(format!(
                "Driver options for network `{}` are applied through the Engine API.",
                network.target
            ));
            patch
                .entry("Networks")
                .or_insert_with(|| json!([]))
                .as_array_mut()
                .expect("array")
                .push(json!({"Target": network.target, "DriverOpts": network.driver_opts}));
        }
    }

    let mut volumes = Vec::new();
    let mut configs = Vec::new();
    let mut top_configs = BTreeMap::new();
    let mut top_volumes = BTreeMap::new();
    for mount in &input.mounts {
        match mount {
            Mount::Bind {
                source,
                target,
                read_only,
            } => volumes.push(VolumeOut {
                kind: "bind",
                source: source.clone(),
                target: target.clone(),
                read_only: *read_only,
            }),
            Mount::Volume {
                name,
                target,
                read_only,
            } => {
                // `stack deploy` rejects an undeclared named volume. Pinning `name` keeps the
                // exact Docker volume (created on first use) instead of a stack-prefixed one.
                top_volumes.insert(name.clone(), NamedVolume { name: name.clone() });
                volumes.push(VolumeOut {
                    kind: "volume",
                    source: name.clone(),
                    target: target.clone(),
                    read_only: *read_only,
                });
            }
            Mount::Config { docker_name, target } => {
                configs.push(ConfigOut {
                    source: docker_name.clone(),
                    target: target.clone(),
                });
                top_configs.insert(
                    docker_name.clone(),
                    ExternalRef {
                        external: true,
                        name: docker_name.clone(),
                    },
                );
            }
        }
    }
    configs.sort_by(|a, b| a.source.cmp(&b.source));

    let mut secrets: Vec<&SecretRef> = input.secrets.iter().collect();
    secrets.sort_by(|a, b| a.name.cmp(&b.name));
    let secret_names: Vec<&str> = secrets.iter().map(|secret| secret.name.as_str()).collect();
    let top_secrets: BTreeMap<String, ExternalRef> = secrets
        .iter()
        .map(|secret| {
            (
                secret.docker_name.clone(),
                ExternalRef {
                    external: true,
                    name: secret.docker_name.clone(),
                },
            )
        })
        .collect();

    // Defensive: a name delivered as a secret must never also appear as plaintext.
    let environment = input
        .environment
        .iter()
        .filter(|(key, _)| !secret_names.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), escape(value)))
        .collect();

    let endpoint = settings.endpoint_spec.as_ref();
    let ports = if kind.is_job() {
        Vec::new()
    } else {
        endpoint
            .map(|spec| {
                spec.ports
                    .iter()
                    .map(|port| PortOut {
                        target: port.target_port,
                        published: port.published_port,
                        protocol: port.protocol().to_owned(),
                        mode: port.publish_mode().to_owned(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    };

    let labels = settings.labels.as_ref().map(|labels| {
        labels
            .iter()
            .map(|(key, value)| (key.clone(), escape(value)))
            .collect::<BTreeMap<_, _>>()
    });

    let service = ServiceOut {
        image,
        command: input.command.iter().map(|part| escape(part)).collect(),
        environment,
        labels: BTreeMap::from([("openoxide.service_id".to_owned(), input.service_id.to_string())]),
        deploy: DeployOut {
            mode: mode.into(),
            replicas,
            endpoint_mode: endpoint.and_then(|spec| spec.mode.clone()),
            labels,
            placement: placement.into_out(),
            update_config: Some(update_out(
                settings.update_config.as_ref(),
                UpdateConfig::dokploy_update_default(),
            )),
            rollback_config: Some(update_out(
                settings.rollback_config.as_ref(),
                UpdateConfig::dokploy_rollback_default(),
            )),
            restart_policy: restart,
            resources: settings.resources.as_ref().map(resources_out),
        },
        healthcheck: settings.healthcheck.as_ref().and_then(healthcheck_out),
        logging: settings.log_driver.as_ref().map(|driver| LoggingOut {
            driver: driver.name.clone(),
            options: driver.options.clone(),
        }),
        ulimits: settings
            .ulimits
            .iter()
            .flatten()
            .map(|ulimit| {
                (
                    ulimit.name.clone(),
                    UlimitOut {
                        soft: ulimit.soft,
                        hard: ulimit.hard,
                    },
                )
            })
            .collect(),
        stop_grace_period: settings.stop_grace_period.map(format_duration),
        networks,
        ports,
        volumes,
        configs,
        secrets: secrets
            .iter()
            .map(|secret| SecretOut {
                source: secret.docker_name.clone(),
                target: secret.name.clone(),
            })
            .collect(),
    };

    let compose = Compose {
        version: "3.8",
        services: BTreeMap::from([("app".to_owned(), service)]),
        networks: top_networks,
        volumes: top_volumes,
        configs: top_configs,
        secrets: top_secrets,
    };
    let yaml = serde_yaml_ng::to_string(&compose).map_err(|error| {
        vec![SettingsError {
            field: "render".into(),
            message: error.to_string(),
        }]
    })?;

    Ok(Rendered {
        yaml,
        warnings,
        api_patch: (!patch.is_empty()).then(|| Value::Object(patch)),
    })
}

impl UpdateConfig {
    /// Dokploy's `generateConfigContainer` defaults.
    pub fn dokploy_update_default() -> Self {
        Self {
            parallelism: Some(1),
            order: Some("start-first".into()),
            failure_action: Some("rollback".into()),
            ..Self::default()
        }
    }

    pub fn dokploy_rollback_default() -> Self {
        Self {
            parallelism: Some(1),
            order: Some("start-first".into()),
            ..Self::default()
        }
    }
}

fn job_concurrency(settings: &SwarmSettings) -> Option<u64> {
    settings
        .mode
        .as_ref()
        .and_then(|mode| mode.replicated_job.as_ref())
        .and_then(|job| job.max_concurrent)
}

/// `repo:tag` -> `repo@sha256:...`; keeps registry ports (`host:5000/repo`) intact.
pub fn pinned_image(image: &str, digest: Option<&str>) -> Result<String, String> {
    if image.is_empty() || image.chars().any(char::is_whitespace) {
        return Err("image reference is empty or contains whitespace".into());
    }
    let Some(digest) = digest else {
        return Ok(image.to_owned());
    };
    let valid = digest
        .strip_prefix("sha256:")
        .is_some_and(|hex| hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()));
    if !valid {
        return Err(format!("`{digest}` is not a sha256 digest"));
    }
    let name = image.split('@').next().unwrap_or(image);
    let last_slash = name.rfind('/').map_or(0, |index| index + 1);
    let repo = match name[last_slash..].find(':') {
        Some(colon) => &name[..last_slash + colon],
        None => name,
    };
    Ok(format!("{repo}@{digest}"))
}

/// `stack deploy` interpolates `$VAR`; literal dollars must be doubled.
fn escape(value: &str) -> String {
    value.replace('$', "$$")
}

fn sorted(mut values: Vec<String>) -> Vec<String> {
    values.sort();
    values.dedup();
    values
}

#[derive(Default)]
struct PlacementParts {
    constraints: Vec<String>,
    preferences: Vec<String>,
    max_replicas: Option<u64>,
    platforms: Vec<(String, String)>,
}

fn placement(settings: &SwarmSettings) -> PlacementParts {
    let Some(placement) = &settings.placement else {
        return PlacementParts::default();
    };
    PlacementParts {
        constraints: placement.constraints.iter().map(|c| normalize_constraint(c)).collect(),
        preferences: placement
            .preferences
            .iter()
            .map(|p| p.spread.spread_descriptor.clone())
            .collect(),
        max_replicas: placement.max_replicas,
        platforms: placement
            .platforms
            .iter()
            .map(|p| (p.architecture.clone(), p.os.clone()))
            .collect(),
    }
}

/// `node.role==worker` -> `node.role == worker`; operator order is preserved.
fn normalize_constraint(constraint: &str) -> String {
    let operator = if constraint
        .find("==")
        .is_some_and(|eq| constraint.find("!=").is_none_or(|ne| eq < ne))
    {
        "=="
    } else {
        "!="
    };
    let (key, value) = constraint.split_once(operator).unwrap_or((constraint, ""));
    format!("{} {operator} {}", key.trim(), value.trim())
}

impl PlacementParts {
    fn into_out(self) -> Option<PlacementOut> {
        if self.constraints.is_empty()
            && self.preferences.is_empty()
            && self.max_replicas.is_none()
            && self.platforms.is_empty()
        {
            return None;
        }
        Some(PlacementOut {
            constraints: self.constraints,
            preferences: self
                .preferences
                .into_iter()
                .map(|spread| PreferenceOut { spread })
                .collect(),
            max_replicas_per_node: self.max_replicas,
            platforms: self
                .platforms
                .into_iter()
                .map(|(architecture, os)| PlatformOut { architecture, os })
                .collect(),
        })
    }
}

fn update_out(config: Option<&UpdateConfig>, defaults: UpdateConfig) -> UpdateOut {
    let config = config.unwrap_or(&defaults);
    UpdateOut {
        parallelism: config.parallelism,
        delay: config.delay.map(format_duration),
        failure_action: config.failure_action.clone(),
        monitor: config.monitor.map(format_duration),
        max_failure_ratio: config.max_failure_ratio,
        order: config.order.clone(),
    }
}

fn restart_out(policy: &super::settings::RestartPolicy) -> RestartOut {
    RestartOut {
        condition: policy.condition.clone(),
        delay: policy.delay.map(format_duration),
        max_attempts: policy.max_attempts,
        window: policy.window.map(format_duration),
    }
}

fn resources_out(resources: &super::settings::Resources) -> ResourcesOut {
    let spec = |spec: &super::settings::ResourceSpec| ResourceSpecOut {
        cpus: spec.nano_cpus.map(format_cpus),
        memory: spec.memory_bytes.map(format_bytes),
    };
    ResourcesOut {
        limits: resources.limits.as_ref().map(spec),
        reservations: resources.reservations.as_ref().map(spec),
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [(u64, &str); 3] = [(1 << 30, "g"), (1 << 20, "m"), (1 << 10, "k")];
    UNITS
        .iter()
        .find(|(size, _)| bytes >= *size && bytes % size == 0)
        .map_or_else(|| format!("{bytes}b"), |(size, unit)| format!("{}{unit}", bytes / size))
}

fn format_cpus(nano: u64) -> String {
    let (whole, frac) = (nano / 1_000_000_000, nano % 1_000_000_000);
    if frac == 0 {
        return whole.to_string();
    }
    format!("{whole}.{}", format!("{frac:09}").trim_end_matches('0'))
}

fn healthcheck_out(check: &super::settings::Healthcheck) -> Option<HealthcheckOut> {
    if check.test.first().is_some_and(|instruction| instruction == "NONE") {
        return Some(HealthcheckOut {
            disable: Some(true),
            ..HealthcheckOut::default()
        });
    }
    let out = HealthcheckOut {
        test: check.test.iter().map(|part| escape(part)).collect(),
        interval: check.interval.filter(|v| *v > 0).map(format_duration),
        timeout: check.timeout.filter(|v| *v > 0).map(format_duration),
        start_period: check.start_period.filter(|v| *v > 0).map(format_duration),
        retries: check.retries,
        disable: None,
    };
    let empty = out.test.is_empty()
        && out.interval.is_none()
        && out.timeout.is_none()
        && out.start_period.is_none()
        && out.retries.is_none();
    (!empty).then_some(out)
}

#[derive(Serialize)]
struct Compose {
    version: &'static str,
    services: BTreeMap<String, ServiceOut>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    networks: BTreeMap<String, ExternalNetwork>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    volumes: BTreeMap<String, NamedVolume>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    configs: BTreeMap<String, ExternalRef>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    secrets: BTreeMap<String, ExternalRef>,
}

#[derive(Serialize)]
struct NamedVolume {
    name: String,
}

#[derive(Serialize)]
struct ExternalNetwork {
    external: bool,
    name: String,
}

#[derive(Serialize)]
struct ExternalRef {
    external: bool,
    name: String,
}

#[derive(Serialize)]
struct ServiceOut {
    image: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    command: Vec<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    environment: BTreeMap<String, String>,
    labels: BTreeMap<String, String>,
    deploy: DeployOut,
    #[serde(skip_serializing_if = "Option::is_none")]
    healthcheck: Option<HealthcheckOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    logging: Option<LoggingOut>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    ulimits: BTreeMap<String, UlimitOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stop_grace_period: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    networks: BTreeMap<String, NetworkOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    ports: Vec<PortOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    volumes: Vec<VolumeOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    configs: Vec<ConfigOut>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    secrets: Vec<SecretOut>,
}

#[derive(Serialize)]
struct DeployOut {
    mode: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    replicas: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    endpoint_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    labels: Option<BTreeMap<String, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    placement: Option<PlacementOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    update_config: Option<UpdateOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rollback_config: Option<UpdateOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    restart_policy: Option<RestartOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    resources: Option<ResourcesOut>,
}

#[derive(Serialize)]
struct PlacementOut {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    constraints: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    preferences: Vec<PreferenceOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_replicas_per_node: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    platforms: Vec<PlatformOut>,
}

#[derive(Serialize)]
struct PreferenceOut {
    spread: String,
}

#[derive(Serialize)]
struct PlatformOut {
    architecture: String,
    os: String,
}

#[derive(Serialize)]
struct UpdateOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    parallelism: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delay: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    failure_action: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    monitor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_failure_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    order: Option<String>,
}

#[derive(Serialize, Default)]
struct RestartOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    condition: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    delay: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_attempts: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    window: Option<String>,
}

#[derive(Serialize)]
struct ResourcesOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    limits: Option<ResourceSpecOut>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reservations: Option<ResourceSpecOut>,
}

#[derive(Serialize)]
struct ResourceSpecOut {
    #[serde(skip_serializing_if = "Option::is_none")]
    cpus: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory: Option<String>,
}

#[derive(Serialize, Default)]
struct HealthcheckOut {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    test: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timeout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_period: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    retries: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    disable: Option<bool>,
}

#[derive(Serialize)]
struct LoggingOut {
    driver: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    options: BTreeMap<String, String>,
}

#[derive(Serialize)]
struct UlimitOut {
    soft: i64,
    hard: i64,
}

#[derive(Serialize)]
struct NetworkOut {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<String>,
}

#[derive(Serialize)]
struct PortOut {
    target: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    published: Option<u16>,
    protocol: String,
    mode: String,
}

#[derive(Serialize)]
struct VolumeOut {
    #[serde(rename = "type")]
    kind: &'static str,
    source: String,
    target: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    read_only: bool,
}

#[derive(Serialize)]
struct ConfigOut {
    source: String,
    target: String,
}

#[derive(Serialize)]
struct SecretOut {
    source: String,
    target: String,
}

/// Re-exported for callers validating names before building `Mount`/`SecretRef`.
pub fn valid_name(name: &str) -> bool {
    is_token(name)
}
