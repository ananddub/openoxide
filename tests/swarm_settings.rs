use app::services::deploy::swarm::settings::*;
use proptest::prelude::*;
use serde_json::json;

fn parse(value: serde_json::Value) -> SwarmSettings {
    serde_json::from_value(value).expect("settings parse")
}

fn errors(value: serde_json::Value) -> Vec<SettingsError> {
    parse(value)
        .validate(&Context::default())
        .expect_err("expected validation errors")
}

fn fields(value: serde_json::Value) -> Vec<String> {
    errors(value).into_iter().map(|error| error.field).collect()
}

fn valid(value: serde_json::Value) {
    if let Err(found) = parse(value).validate(&Context::default()) {
        panic!("unexpected errors: {found:?}");
    }
}

#[test]
fn empty_settings_are_valid() {
    valid(json!({}));
}

#[test]
fn mode_requires_exactly_one_variant() {
    valid(json!({"mode": {"Replicated": {"Replicas": 3}}}));
    valid(json!({"mode": {"Global": {}}}));
    valid(json!({"mode": {"ReplicatedJob": {"MaxConcurrent": 2, "TotalCompletions": 10}}}));
    valid(json!({"mode": {"GlobalJob": {}}}));
    assert_eq!(fields(json!({"mode": {}})), ["mode"]);
    assert_eq!(fields(json!({"mode": {"Global": {}, "Replicated": {}}})), ["mode"]);
    assert_eq!(
        fields(json!({"mode": {"Replicated": {"Replicas": 1001}}})),
        ["mode.Replicated.Replicas"]
    );
    assert_eq!(
        fields(json!({"mode": {"ReplicatedJob": {"MaxConcurrent": 0}}})),
        ["mode.ReplicatedJob.MaxConcurrent"]
    );
}

#[test]
fn global_mode_ignores_replicas() {
    let settings = parse(json!({"mode": {"Global": {}}}));
    assert_eq!(settings.effective_replicas(5), None);
    let settings = parse(json!({"mode": {"Replicated": {"Replicas": 2}}}));
    assert_eq!(settings.effective_replicas(5), Some(2));
    assert_eq!(parse(json!({})).effective_replicas(5), Some(5));
}

#[test]
fn databases_forbid_global_and_job_modes() {
    let context = Context {
        is_database: true,
        ..Context::default()
    };
    for mode in [
        json!({"Global": {}}),
        json!({"GlobalJob": {}}),
        json!({"ReplicatedJob": {}}),
    ] {
        assert!(parse(json!({"mode": mode})).validate(&context).is_err());
    }
    assert!(
        parse(json!({"mode": {"Replicated": {"Replicas": 1}}}))
            .validate(&context)
            .is_ok()
    );
}

#[test]
fn job_modes_forbid_ports_and_restart() {
    assert_eq!(
        fields(
            json!({"mode": {"GlobalJob": {}}, "endpoint_spec": {"Ports": [{"TargetPort": 80, "PublishMode": "host"}]}})
        ),
        ["endpoint_spec.Ports"]
    );
    assert_eq!(
        fields(json!({"mode": {"GlobalJob": {}}, "restart_policy": {"Condition": "any"}})),
        ["restart_policy.Condition"]
    );
    valid(json!({"mode": {"GlobalJob": {}}, "restart_policy": {"Condition": "none"}}));
}

#[test]
fn placement_constraints_are_checked() {
    for good in [
        "node.role==worker",
        "node.role == manager",
        "node.labels.zone!=a",
        "engine.labels.disk==ssd",
        "node.hostname==web-1",
    ] {
        valid(json!({"placement": {"Constraints": [good]}}));
    }
    for bad in [
        "role==worker",
        "node.role",
        "node.role==",
        "node.role==a b",
        "node.role==$(id)",
        "node.role==a;b",
        "node.==x",
        "foo.bar==x",
    ] {
        assert_eq!(
            fields(json!({"placement": {"Constraints": [bad]}})),
            ["placement.Constraints[0]"],
            "{bad}"
        );
    }
}

#[test]
fn placement_preferences_platforms_and_max_replicas() {
    valid(json!({"placement": {
        "Preferences": [{"Spread": {"SpreadDescriptor": "node.labels.zone"}}, {"Spread": {"SpreadDescriptor": "node.role"}}],
        "MaxReplicas": 2,
        "Platforms": [{"Architecture": "amd64", "OS": "linux"}],
    }}));
    assert_eq!(
        fields(json!({"placement": {"Preferences": [{"Spread": {"SpreadDescriptor": "label.zone"}}]}})),
        ["placement.Preferences[0].Spread.SpreadDescriptor"]
    );
    assert_eq!(
        fields(json!({"placement": {"MaxReplicas": 0}})),
        ["placement.MaxReplicas"]
    );
    assert_eq!(
        fields(json!({"placement": {"Platforms": [{"Architecture": "", "OS": "linux"}]}})),
        ["placement.Platforms[0].Architecture"]
    );
}

#[test]
fn update_and_rollback_config_share_rules() {
    for section in ["update_config", "rollback_config"] {
        valid(json!({section: {
            "Parallelism": 0, "Delay": 5_000_000_000u64, "FailureAction": "rollback",
            "Monitor": 1_000_000_000u64, "MaxFailureRatio": 0.5, "Order": "start-first",
        }}));
        assert_eq!(
            fields(json!({section: {"FailureAction": "explode"}})),
            [format!("{section}.FailureAction")]
        );
        assert_eq!(
            fields(json!({section: {"Order": "middle"}})),
            [format!("{section}.Order")]
        );
        assert_eq!(
            fields(json!({section: {"MaxFailureRatio": 1.5}})),
            [format!("{section}.MaxFailureRatio")]
        );
        assert_eq!(
            fields(json!({section: {"MaxFailureRatio": -0.1}})),
            [format!("{section}.MaxFailureRatio")]
        );
    }
}

#[test]
fn restart_policy_rules() {
    valid(json!({"restart_policy": {"Condition": "on-failure", "MaxAttempts": 3, "Delay": 1, "Window": 2}}));
    valid(json!({"restart_policy": {"Condition": "any"}}));
    assert_eq!(
        fields(json!({"restart_policy": {"Condition": "sometimes"}})),
        ["restart_policy.Condition"]
    );
    assert_eq!(
        fields(json!({"restart_policy": {"Condition": "any", "MaxAttempts": 3}})),
        ["restart_policy.MaxAttempts"]
    );
    assert_eq!(
        fields(json!({"restart_policy": {"MaxAttempts": 3}})),
        ["restart_policy.MaxAttempts"]
    );
}

#[test]
fn healthcheck_test_forms() {
    valid(
        json!({"healthcheck": {"Test": ["CMD", "curl", "-f", "http://localhost"], "Interval": 30_000_000_000u64, "Retries": 3}}),
    );
    valid(json!({"healthcheck": {"Test": ["CMD-SHELL", "curl -f http://localhost || exit 1"]}}));
    valid(json!({"healthcheck": {"Test": ["NONE"]}}));
    valid(json!({"healthcheck": {"Interval": 0}}));
    for bad in [
        json!(["curl"]),
        json!(["CMD"]),
        json!(["CMD-SHELL", " "]),
        json!(["NONE", "x"]),
        json!(["CMD-SHELL", "a", "b"]),
    ] {
        assert_eq!(fields(json!({"healthcheck": {"Test": bad}})), ["healthcheck.Test"]);
    }
    assert_eq!(
        fields(json!({"healthcheck": {"Timeout": 500}})),
        ["healthcheck.Timeout"]
    );
    assert_eq!(
        fields(json!({"healthcheck": {"StartPeriod": 999_999_999u64}})),
        ["healthcheck.StartPeriod"]
    );
}

#[test]
fn labels_reject_reserved_prefixes() {
    valid(json!({"labels": {"team": "core", "traefik.enable": "true"}}));
    assert_eq!(fields(json!({"labels": {"openoxide.service_id": "9"}})), ["labels"]);
    assert_eq!(
        fields(json!({"labels": {"com.docker.stack.namespace": "x"}})),
        ["labels"]
    );
    assert_eq!(fields(json!({"labels": {"bad key": "x"}})), ["labels"]);
    assert_eq!(fields(json!({"labels": {"": "x"}})), ["labels"]);
}

#[test]
fn networks_rules() {
    valid(json!({"networks": [{"Target": "backend", "Aliases": ["api"], "DriverOpts": {"encrypted": "true"}}]}));
    assert_eq!(fields(json!({"networks": [{"Target": "-x"}]})), ["networks[0].Target"]);
    assert_eq!(
        fields(json!({"networks": [{"Target": "openoxide-swarm"}]})),
        ["networks[0].Target"]
    );
    assert_eq!(
        fields(json!({"networks": [{"Target": "a"}, {"Target": "a"}]})),
        ["networks[1].Target"]
    );
    assert_eq!(
        fields(json!({"networks": [{"Target": "a", "Aliases": ["bad alias"]}]})),
        ["networks[0].Aliases"]
    );
}

#[test]
fn stop_grace_period_bounds() {
    valid(json!({"stop_grace_period": 0}));
    valid(json!({"stop_grace_period": 3_600_000_000_000u64}));
    assert_eq!(
        fields(json!({"stop_grace_period": 3_600_000_000_001u64})),
        ["stop_grace_period"]
    );
}

#[test]
fn endpoint_spec_rules() {
    valid(
        json!({"endpoint_spec": {"Mode": "vip", "Ports": [{"TargetPort": 8080, "PublishedPort": 8080, "Protocol": "tcp", "PublishMode": "ingress"}]}}),
    );
    valid(json!({"endpoint_spec": {"Mode": "dnsrr", "Ports": [{"TargetPort": 8080, "PublishMode": "host"}]}}));
    assert_eq!(
        fields(json!({"endpoint_spec": {"Mode": "magic"}})),
        ["endpoint_spec.Mode"]
    );
    // dnsrr cannot publish through the ingress routing mesh, and ingress is the default.
    assert_eq!(
        fields(
            json!({"endpoint_spec": {"Mode": "dnsrr", "Ports": [{"TargetPort": 80, "PublishedPort": 8080, "PublishMode": "ingress"}]}})
        ),
        ["endpoint_spec.Ports[0].PublishMode"]
    );
    assert_eq!(
        fields(json!({"endpoint_spec": {"Mode": "dnsrr", "Ports": [{"TargetPort": 80, "PublishedPort": 8080}]}})),
        ["endpoint_spec.Ports[0].PublishMode"]
    );
    assert_eq!(
        fields(json!({"endpoint_spec": {"Ports": [{"TargetPort": 0}]}})),
        ["endpoint_spec.Ports[0].TargetPort"]
    );
    assert_eq!(
        fields(json!({"endpoint_spec": {"Ports": [{"TargetPort": 1, "Protocol": "icmp"}]}})),
        ["endpoint_spec.Ports[0].Protocol"]
    );
    assert_eq!(
        fields(json!({"endpoint_spec": {"Ports": [{"TargetPort": 1, "PublishMode": "x"}]}})),
        ["endpoint_spec.Ports[0].PublishMode"]
    );
    assert_eq!(
        fields(json!({"endpoint_spec": {"Ports": [{"TargetPort": 1, "PublishedPort": 443}]}})),
        ["endpoint_spec.Ports[0].PublishedPort"]
    );
    assert_eq!(
        fields(
            json!({"endpoint_spec": {"Ports": [{"TargetPort": 1, "PublishedPort": 9000}, {"TargetPort": 2, "PublishedPort": 9000}]}})
        ),
        ["endpoint_spec.Ports[1].PublishedPort"]
    );
    valid(
        json!({"endpoint_spec": {"Ports": [{"TargetPort": 1, "PublishedPort": 9000}, {"TargetPort": 2, "PublishedPort": 9000, "Protocol": "udp"}]}}),
    );
}

#[test]
fn endpoint_spec_rejects_panel_ports() {
    let context = Context {
        reserved_ports: vec![8000],
        ..Context::default()
    };
    let settings = parse(json!({"endpoint_spec": {"Ports": [{"TargetPort": 1, "PublishedPort": 8000}]}}));
    assert!(settings.validate(&context).is_err());
}

#[test]
fn port_numbers_out_of_range_fail_to_parse() {
    assert!(
        serde_json::from_value::<SwarmSettings>(json!({"endpoint_spec": {"Ports": [{"TargetPort": 70000}]}})).is_err()
    );
}

#[test]
fn log_driver_rules() {
    valid(json!({"log_driver": {"Name": "json-file", "Options": {"max-size": "10m", "max-file": "3"}}}));
    valid(json!({"log_driver": {"Name": "awslogs", "Options": {"awslogs-region": "us-east-1"}}}));
    valid(json!({"log_driver": {"Name": "splunk", "Options": {"splunk-url": "https://splunk:8088"}}}));
    assert_eq!(fields(json!({"log_driver": {"Name": "bogus"}})), ["log_driver.Name"]);
    assert_eq!(
        fields(json!({"log_driver": {"Name": "local", "Options": {"Max Size": "1"}}})),
        ["log_driver.Options"]
    );
}

#[test]
fn ulimit_rules() {
    valid(
        json!({"ulimits": [{"Name": "nofile", "Soft": 1024, "Hard": 4096}, {"Name": "memlock", "Soft": -1, "Hard": -1}, {"Name": "nproc", "Soft": 10, "Hard": -1}]}),
    );
    assert_eq!(
        fields(json!({"ulimits": [{"Name": "nofile", "Soft": 5000, "Hard": 4096}]})),
        ["ulimits[0].Soft"]
    );
    assert_eq!(
        fields(json!({"ulimits": [{"Name": "nofile", "Soft": -1, "Hard": 10}]})),
        ["ulimits[0].Soft"]
    );
    assert_eq!(
        fields(json!({"ulimits": [{"Name": "nofile", "Soft": -2, "Hard": 10}]})),
        ["ulimits[0].Soft"]
    );
    assert_eq!(
        fields(json!({"ulimits": [{"Name": "bogus", "Soft": 1, "Hard": 1}]})),
        ["ulimits[0].Name"]
    );
    assert_eq!(
        fields(
            json!({"ulimits": [{"Name": "nofile", "Soft": 1, "Hard": 1}, {"Name": "nofile", "Soft": 1, "Hard": 1}]})
        ),
        ["ulimits[1].Name"]
    );
}

#[test]
fn resource_rules() {
    valid(json!({"resources": {
        "Limits": {"NanoCPUs": 2_000_000_000u64, "MemoryBytes": 536_870_912u64},
        "Reservations": {"NanoCPUs": 500_000_000u64, "MemoryBytes": 134_217_728u64},
    }}));
    assert_eq!(
        fields(
            json!({"resources": {"Limits": {"NanoCPUs": 1_000_000_000u64}, "Reservations": {"NanoCPUs": 2_000_000_000u64}}})
        ),
        ["resources.reservations.NanoCPUs"]
    );
    assert_eq!(
        fields(
            json!({"resources": {"Limits": {"MemoryBytes": 10_000_000u64}, "Reservations": {"MemoryBytes": 20_000_000u64}}})
        ),
        ["resources.reservations.MemoryBytes"]
    );
    assert_eq!(
        fields(json!({"resources": {"Limits": {"MemoryBytes": 1024}}})),
        ["resources.limits.MemoryBytes"]
    );
    assert_eq!(
        fields(json!({"resources": {"Limits": {"NanoCPUs": 0}}})),
        ["resources.limits.NanoCPUs"]
    );
}

#[test]
fn pinned_node_must_be_plain() {
    valid(json!({"pinned_node": "worker-1.internal"}));
    assert_eq!(fields(json!({"pinned_node": "a b; rm"})), ["pinned_node"]);
}

#[test]
fn all_errors_are_reported_together() {
    let found =
        fields(json!({"update_config": {"Order": "x"}, "labels": {"openoxide.a": "b"}, "stop_grace_period": u64::MAX}));
    assert_eq!(found.len(), 3);
}

#[test]
fn unknown_fields_are_rejected() {
    assert!(serde_json::from_value::<SwarmSettings>(json!({"nope": 1})).is_err());
    assert!(serde_json::from_value::<SwarmSettings>(json!({"update_config": {"Nope": 1}})).is_err());
}

#[test]
fn durations_format_like_go() {
    assert_eq!(format_duration(0), "0s");
    assert_eq!(format_duration(10_000_000_000), "10s");
    assert_eq!(format_duration(90_000_000_000), "1m30s");
    assert_eq!(format_duration(3_600_000_000_000), "1h");
    assert_eq!(format_duration(3_661_000_000_000), "1h1m1s");
    assert_eq!(format_duration(1_500_000_000), "1500ms");
    assert_eq!(format_duration(1_234), "1234ns");
}

fn full_settings() -> SwarmSettings {
    parse(json!({
        "mode": {"Replicated": {"Replicas": 3}},
        "placement": {"Constraints": ["node.role==worker"], "MaxReplicas": 2,
            "Preferences": [{"Spread": {"SpreadDescriptor": "node.labels.zone"}}],
            "Platforms": [{"Architecture": "amd64", "OS": "linux"}]},
        "update_config": {"Parallelism": 2, "Delay": 1, "FailureAction": "pause", "Monitor": 2, "MaxFailureRatio": 0.25, "Order": "stop-first"},
        "rollback_config": {"Parallelism": 1, "Delay": 1, "FailureAction": "pause", "Monitor": 2, "MaxFailureRatio": 0.25, "Order": "stop-first"},
        "restart_policy": {"Condition": "on-failure", "Delay": 5, "MaxAttempts": 4, "Window": 9},
        "healthcheck": {"Test": ["CMD", "true"], "Interval": 1_000_000_000u64, "Timeout": 2_000_000_000u64, "StartPeriod": 3_000_000_000u64, "Retries": 5},
        "labels": {"a": "b"},
        "networks": [{"Target": "n", "Aliases": ["x"], "DriverOpts": {"k": "v"}}],
        "stop_grace_period": 1,
        "endpoint_spec": {"Mode": "vip", "Ports": [{"Protocol": "udp", "TargetPort": 1, "PublishedPort": 2, "PublishMode": "host"}]},
        "log_driver": {"Name": "local", "Options": {"a": "b"}},
        "ulimits": [{"Name": "nofile", "Soft": 1, "Hard": 2}],
        "resources": {"Limits": {"NanoCPUs": 1, "MemoryBytes": 7_000_000u64}, "Reservations": {"NanoCPUs": 1, "MemoryBytes": 7_000_000u64}},
        "pinned_node": "n1",
        "detach_default_network": true,
    }))
}

#[test]
fn fully_populated_settings_round_trip_and_validate() {
    let settings = full_settings();
    settings.validate(&Context::default()).expect("valid");
    assert_eq!(SwarmSettings::from_json(&settings.to_json()).unwrap(), settings);
}

proptest! {
    #[test]
    fn arbitrary_json_never_panics(input in ".{0,200}") {
        let _ = SwarmSettings::from_json(&input);
    }

    #[test]
    fn arbitrary_structures_never_panic_and_round_trip(
        replicas in proptest::option::of(0u64..2000),
        constraint in "[ -~]{0,30}",
        label_key in "[ -~]{0,12}",
        label_value in "[ -~]{0,12}",
        grace in proptest::option::of(any::<u64>()),
        soft in -3i64..100,
        hard in -3i64..100,
        ratio in proptest::option::of((0u32..300).prop_map(|n| f64::from(n) / 100.0)),
        published in proptest::option::of(any::<u16>()),
    ) {
        let settings = SwarmSettings {
            mode: Some(ModeSettings { replicated: Some(Replicated { replicas }), ..ModeSettings::default() }),
            placement: Some(Placement { constraints: vec![constraint], ..Placement::default() }),
            labels: Some([(label_key, label_value)].into()),
            stop_grace_period: grace,
            ulimits: Some(vec![Ulimit { name: "nofile".into(), soft, hard }]),
            update_config: Some(UpdateConfig { max_failure_ratio: ratio, ..UpdateConfig::default() }),
            endpoint_spec: Some(EndpointSpec {
                ports: vec![EndpointPort { target_port: 80, published_port: published, ..EndpointPort::default() }],
                ..EndpointSpec::default()
            }),
            ..SwarmSettings::default()
        };
        let _ = settings.validate(&Context::default());
        prop_assert_eq!(SwarmSettings::from_json(&settings.to_json()).unwrap(), settings);
    }
}

#[test]
fn json_keys_match_the_typescript_schema_fixture() {
    let schema: serde_json::Value = serde_json::from_str(include_str!(
        "../resources/js/components/services/swarm/settings.schema.json"
    ))
    .unwrap();
    let produced = serde_json::to_value(full_settings()).unwrap();
    assert_eq!(key_paths(&produced), key_paths(&schema));
}

/// Object-key paths with array elements collapsed to `[]`.
fn key_paths(value: &serde_json::Value) -> std::collections::BTreeSet<String> {
    fn walk(value: &serde_json::Value, prefix: &str, out: &mut std::collections::BTreeSet<String>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    let path = format!("{prefix}/{key}");
                    out.insert(path.clone());
                    // Free-form maps (labels, options) have user-chosen keys.
                    if !["labels", "Options", "DriverOpts"].contains(&key.as_str()) {
                        walk(child, &path, out);
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter().for_each(|item| walk(item, &format!("{prefix}[]"), out)),
            _ => {}
        }
    }
    let mut out = Default::default();
    walk(value, "", &mut out);
    out
}
