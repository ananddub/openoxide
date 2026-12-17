//! The TypeScript `SwarmSettings` and the Rust struct must name the same JSON keys. The fixture is a
//! fully populated example the TS types are checked against; this test fails when either side gains
//! or loses a field without the other.

use std::collections::{BTreeMap, BTreeSet};

use app::services::deploy::swarm::SwarmSettings;
use app::services::deploy::swarm::settings::{
    Empty, EndpointPort, EndpointSpec, Healthcheck, LogDriver, ModeSettings, NetworkAttachment, Placement, Platform,
    Preference, Replicated, ReplicatedJob, ResourceSpec, Resources, RestartPolicy, Spread, Ulimit, UpdateConfig,
};
use serde_json::Value;

const FIXTURE: &str = include_str!("../resources/js/components/services/swarm/settings.schema.json");

/// Dotted key paths; maps whose keys are user data (labels, options) stand for themselves.
fn paths(value: &Value, prefix: &str, out: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                if matches!(path.as_str(), "labels" | "networks.DriverOpts" | "log_driver.Options") {
                    out.insert(path);
                } else {
                    out.insert(path.clone());
                    paths(child, &path, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| paths(item, prefix, out)),
        _ => {}
    }
}

fn update_config() -> UpdateConfig {
    UpdateConfig {
        parallelism: Some(2),
        delay: Some(1),
        failure_action: Some("pause".into()),
        monitor: Some(2),
        max_failure_ratio: Some(0.25),
        order: Some("stop-first".into()),
    }
}

/// Every field set, written as struct literals so a new Rust field stops this from compiling.
fn populated() -> SwarmSettings {
    let options = BTreeMap::from([("a".to_string(), "b".to_string())]);
    let spec = || ResourceSpec {
        nano_cpus: Some(1),
        memory_bytes: Some(7_000_000),
    };
    SwarmSettings {
        mode: Some(ModeSettings {
            replicated: Some(Replicated { replicas: Some(3) }),
            global: Some(Empty {}),
            replicated_job: Some(ReplicatedJob {
                max_concurrent: Some(1),
                total_completions: Some(1),
            }),
            global_job: Some(Empty {}),
        }),
        placement: Some(Placement {
            constraints: vec!["node.role==worker".into()],
            preferences: vec![Preference {
                spread: Spread {
                    spread_descriptor: "node.labels.zone".into(),
                },
            }],
            max_replicas: Some(2),
            platforms: vec![Platform {
                architecture: "amd64".into(),
                os: "linux".into(),
            }],
        }),
        update_config: Some(update_config()),
        rollback_config: Some(update_config()),
        restart_policy: Some(RestartPolicy {
            condition: Some("on-failure".into()),
            delay: Some(5),
            max_attempts: Some(4),
            window: Some(9),
        }),
        healthcheck: Some(Healthcheck {
            test: vec!["CMD".into(), "true".into()],
            interval: Some(1),
            timeout: Some(2),
            start_period: Some(3),
            retries: Some(5),
        }),
        labels: Some(options.clone()),
        networks: Some(vec![NetworkAttachment {
            target: "n".into(),
            aliases: vec!["x".into()],
            driver_opts: options.clone(),
        }]),
        stop_grace_period: Some(1),
        endpoint_spec: Some(EndpointSpec {
            mode: Some("vip".into()),
            ports: vec![EndpointPort {
                protocol: Some("udp".into()),
                target_port: 1,
                published_port: Some(2),
                publish_mode: Some("host".into()),
            }],
        }),
        log_driver: Some(LogDriver {
            name: "local".into(),
            options,
        }),
        ulimits: Some(vec![Ulimit {
            name: "nofile".into(),
            soft: 1,
            hard: 2,
        }]),
        resources: Some(Resources {
            limits: Some(spec()),
            reservations: Some(spec()),
        }),
        pinned_node: Some("n1".into()),
        detach_default_network: true,
    }
}

#[test]
fn rust_and_typescript_settings_name_the_same_json_keys() {
    let mut rust = BTreeSet::new();
    paths(&serde_json::to_value(populated()).unwrap(), "", &mut rust);
    // `mode` holds exactly one variant, so the fixture shows `Replicated` only; the other variants
    // are covered by `swarm_settings.rs`.
    rust.retain(|path| {
        !["mode.Global", "mode.GlobalJob"].contains(&path.as_str()) && !path.starts_with("mode.ReplicatedJob")
    });
    let mut typescript = BTreeSet::new();
    paths(&serde_json::from_str::<Value>(FIXTURE).unwrap(), "", &mut typescript);

    let only_rust: Vec<_> = rust.difference(&typescript).collect();
    let only_typescript: Vec<_> = typescript.difference(&rust).collect();
    assert!(
        only_rust.is_empty() && only_typescript.is_empty(),
        "Rust-only keys: {only_rust:?}; fixture-only keys: {only_typescript:?}"
    );
}

#[test]
fn the_fixture_is_valid_settings_and_round_trips_unchanged() {
    let parsed = SwarmSettings::from_json(FIXTURE).expect("the fixture parses with unknown fields denied");
    let again: Value = serde_json::from_str(&parsed.to_json()).unwrap();
    assert_eq!(again, serde_json::from_str::<Value>(FIXTURE).unwrap());
}
