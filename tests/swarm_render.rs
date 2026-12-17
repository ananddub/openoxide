use std::collections::BTreeMap;
use std::path::PathBuf;

use app::services::deploy::swarm::render::{Mount, RenderInput, SecretRef, pinned_image, render, stack_name};
use app::services::deploy::swarm::settings::{Context, SwarmSettings};
use serde_json::json;

const DIGEST: &str = "sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn input<'a>() -> RenderInput<'a> {
    RenderInput {
        service_id: 42,
        image: "nginx:1.27",
        image_digest: None,
        replicas: 2,
        command: Vec::new(),
        environment: BTreeMap::new(),
        secrets: Vec::new(),
        mounts: Vec::new(),
        first_deploy_node: None,
        context: Context::default(),
    }
}

fn settings(value: serde_json::Value) -> SwarmSettings {
    serde_json::from_value(value).unwrap()
}

fn yaml(input: &RenderInput, settings: &SwarmSettings) -> String {
    render(input, settings).expect("render").yaml
}

/// Compares against `tests/fixtures/swarm/{name}.golden`; set `UPDATE_SWARM_FIXTURES=1` to rewrite.
fn assert_golden(name: &str, actual: &str) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/swarm/{name}.golden"));
    if std::env::var_os("UPDATE_SWARM_FIXTURES").is_some() {
        std::fs::write(&path, actual).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("missing fixture {name}.golden"));
    assert_eq!(actual, expected, "fixture {name}.golden drifted");
}

fn parsed(yaml: &str) -> serde_yaml_ng::Value {
    serde_yaml_ng::from_str(yaml).expect("valid yaml")
}

#[test]
fn minimal_service_matches_golden() {
    assert_golden("minimal", &yaml(&input(), &SwarmSettings::default()));
}

#[test]
fn registry_digest_pins_the_image() {
    let mut input = input();
    input.image = "registry.example.com:5000/team/app:v3";
    input.image_digest = Some(DIGEST);
    let out = yaml(&input, &SwarmSettings::default());
    assert!(
        out.contains(&format!("image: registry.example.com:5000/team/app@{DIGEST}")),
        "{out}"
    );
    assert_golden("digest", &out);
}

#[test]
fn pinned_image_handles_tags_ports_and_digests() {
    assert_eq!(pinned_image("nginx", Some(DIGEST)).unwrap(), format!("nginx@{DIGEST}"));
    assert_eq!(
        pinned_image("nginx:1", Some(DIGEST)).unwrap(),
        format!("nginx@{DIGEST}")
    );
    assert_eq!(
        pinned_image("host:5000/a", Some(DIGEST)).unwrap(),
        format!("host:5000/a@{DIGEST}")
    );
    assert_eq!(
        pinned_image("a@sha256:old", Some(DIGEST)).unwrap(),
        format!("a@{DIGEST}")
    );
    assert_eq!(pinned_image("nginx:1", None).unwrap(), "nginx:1");
    assert!(pinned_image("nginx", Some("sha256:short")).is_err());
    assert!(pinned_image("", None).is_err());
}

#[test]
fn rendering_is_deterministic() {
    let mut input = input();
    input.environment = BTreeMap::from([("Z".into(), "1".into()), ("A".into(), "2".into())]);
    let settings = settings(
        json!({"labels": {"z": "1", "a": "2"}, "networks": [{"Target": "b", "Aliases": ["y", "x"]}, {"Target": "a"}]}),
    );
    let first = yaml(&input, &settings);
    assert_eq!(first, yaml(&input, &settings));
    assert!(first.find("A:").unwrap() < first.find("Z:").unwrap());
    assert!(first.find("a: '2'").or(first.find("a: \"2\"")).unwrap() < first.find("z:").unwrap());
}

#[test]
fn default_network_alias_and_dokploy_defaults() {
    let doc = parsed(&yaml(&input(), &SwarmSettings::default()));
    let app = &doc["services"]["app"];
    assert_eq!(doc["version"], "3.8");
    assert_eq!(app["networks"]["openoxide-swarm"]["aliases"][0], "openoxide-svc-42");
    assert_eq!(stack_name(42), "openoxide-svc-42");
    assert_eq!(doc["networks"]["openoxide-swarm"]["external"], true);
    assert_eq!(app["deploy"]["update_config"]["order"], "start-first");
    assert_eq!(app["deploy"]["update_config"]["failure_action"], "rollback");
    assert_eq!(app["deploy"]["update_config"]["parallelism"], 1);
    assert_eq!(app["deploy"]["rollback_config"]["order"], "start-first");
    assert_eq!(app["deploy"]["replicas"], 2);
    assert_eq!(app["labels"]["openoxide.service_id"], "42");
}

#[test]
fn explicit_update_config_replaces_defaults() {
    let out = yaml(
        &input(),
        &settings(json!({"update_config": {"Order": "stop-first", "Delay": 10_000_000_000u64}})),
    );
    let doc = parsed(&out);
    let update = &doc["services"]["app"]["deploy"]["update_config"];
    assert_eq!(update["order"], "stop-first");
    assert_eq!(update["delay"], "10s");
    assert!(update["failure_action"].is_null());
}

#[test]
fn detach_default_network_drops_openoxide_swarm() {
    let doc = parsed(&yaml(
        &input(),
        &settings(json!({"detach_default_network": true, "networks": [{"Target": "backend", "Aliases": ["api"]}]})),
    ));
    assert!(doc["networks"]["openoxide-swarm"].is_null());
    assert_eq!(doc["services"]["app"]["networks"]["backend"]["aliases"][0], "api");
}

#[test]
fn mounts_without_placement_pin_to_the_first_deploy_node() {
    let mut input = input();
    input.mounts = vec![Mount::Volume {
        name: "data".into(),
        target: "/var/lib/data".into(),
        read_only: false,
    }];
    input.first_deploy_node = Some("node-a");
    let rendered = render(&input, &SwarmSettings::default()).unwrap();
    let doc = parsed(&rendered.yaml);
    assert_eq!(
        doc["services"]["app"]["deploy"]["placement"]["constraints"][0],
        "node.hostname == node-a"
    );
    assert_eq!(rendered.warnings.len(), 1);
    assert_golden("database_pinned", &rendered.yaml);
}

#[test]
fn mounts_without_any_known_node_fall_back_to_manager() {
    let mut input = input();
    input.mounts = vec![Mount::Bind {
        source: "/srv/x".into(),
        target: "/x".into(),
        read_only: true,
    }];
    let doc = parsed(&yaml(&input, &SwarmSettings::default()));
    assert_eq!(
        doc["services"]["app"]["deploy"]["placement"]["constraints"][0],
        "node.role == manager"
    );
}

#[test]
fn explicit_placement_disables_auto_pinning() {
    let mut input = input();
    input.mounts = vec![Mount::Volume {
        name: "data".into(),
        target: "/d".into(),
        read_only: false,
    }];
    input.first_deploy_node = Some("node-a");
    let out = yaml(
        &input,
        &settings(json!({"placement": {"Constraints": ["node.role==worker"]}})),
    );
    assert!(out.contains("node.role == worker"));
    assert!(!out.contains("node-a"));
}

#[test]
fn settings_pinned_node_beats_first_deploy_node_and_config_mounts_do_not_pin() {
    let mut input = input();
    input.mounts = vec![Mount::Volume {
        name: "d".into(),
        target: "/d".into(),
        read_only: false,
    }];
    input.first_deploy_node = Some("node-a");
    assert!(yaml(&input, &settings(json!({"pinned_node": "node-b"}))).contains("node.hostname == node-b"));

    input.mounts = vec![Mount::Config {
        docker_name: "openoxide-cfg-1".into(),
        target: "/etc/app.conf".into(),
    }];
    input.first_deploy_node = None;
    let out = yaml(&input, &SwarmSettings::default());
    assert!(!out.contains("placement"));
    let doc = parsed(&out);
    assert_eq!(doc["configs"]["openoxide-cfg-1"]["external"], true);
    assert_eq!(doc["services"]["app"]["configs"][0]["target"], "/etc/app.conf");
}

#[test]
fn secrets_are_references_never_values() {
    let mut input = input();
    input.secrets = vec![SecretRef {
        name: "DB_PASSWORD".into(),
        docker_name: "openoxide-svc-42-db_password".into(),
    }];
    // A caller slip: the same name arrives as plaintext too. It must not reach the YAML.
    input.environment = BTreeMap::from([
        ("DB_PASSWORD".into(), "hunter2-sentinel".into()),
        ("MODE".into(), "prod".into()),
    ]);
    let out = yaml(&input, &SwarmSettings::default());
    assert!(!out.contains("hunter2-sentinel"), "{out}");
    let doc = parsed(&out);
    assert_eq!(
        doc["services"]["app"]["secrets"][0]["source"],
        "openoxide-svc-42-db_password"
    );
    assert_eq!(doc["services"]["app"]["secrets"][0]["target"], "DB_PASSWORD");
    assert_eq!(doc["secrets"]["openoxide-svc-42-db_password"]["external"], true);
    assert_eq!(doc["services"]["app"]["environment"]["MODE"], "prod");
    assert!(doc["services"]["app"]["environment"]["DB_PASSWORD"].is_null());
}

#[test]
fn dollars_are_escaped_for_stack_interpolation() {
    let mut input = input();
    input.environment = BTreeMap::from([("PRICE".into(), "$5".into())]);
    input.command = vec!["echo".into(), "$HOME".into()];
    let doc = parsed(&yaml(&input, &settings(json!({"labels": {"k": "a$b"}}))));
    assert_eq!(doc["services"]["app"]["environment"]["PRICE"], "$$5");
    assert_eq!(doc["services"]["app"]["command"][1], "$$HOME");
    assert_eq!(doc["services"]["app"]["deploy"]["labels"]["k"], "a$$b");
}

#[test]
fn dnsrr_with_ingress_ports_is_rejected_but_host_mode_renders() {
    let bad =
        settings(json!({"endpoint_spec": {"Mode": "dnsrr", "Ports": [{"TargetPort": 80, "PublishedPort": 8080}]}}));
    assert!(render(&input(), &bad).is_err());
    let good = settings(
        json!({"endpoint_spec": {"Mode": "dnsrr", "Ports": [{"TargetPort": 80, "PublishedPort": 8080, "PublishMode": "host"}]}}),
    );
    let doc = parsed(&yaml(&input(), &good));
    assert_eq!(doc["services"]["app"]["deploy"]["endpoint_mode"], "dnsrr");
    assert_eq!(doc["services"]["app"]["ports"][0]["mode"], "host");
    assert_eq!(doc["services"]["app"]["ports"][0]["published"], 8080);
}

#[test]
fn global_mode_omits_replicas() {
    let out = yaml(&input(), &settings(json!({"mode": {"Global": {}}})));
    let doc = parsed(&out);
    assert_eq!(doc["services"]["app"]["deploy"]["mode"], "global");
    assert!(doc["services"]["app"]["deploy"]["replicas"].is_null());
    assert_golden("global", &out);
}

#[test]
fn replicated_job_forces_no_restart_and_hands_totals_to_the_engine_api() {
    let rendered = render(
        &input(),
        &settings(json!({"mode": {"ReplicatedJob": {"MaxConcurrent": 2, "TotalCompletions": 9}}})),
    )
    .unwrap();
    let doc = parsed(&rendered.yaml);
    assert_eq!(doc["services"]["app"]["deploy"]["mode"], "replicated-job");
    assert_eq!(doc["services"]["app"]["deploy"]["replicas"], 2);
    assert_eq!(doc["services"]["app"]["deploy"]["restart_policy"]["condition"], "none");
    assert!(doc["services"]["app"]["ports"].is_null());
    assert_eq!(
        rendered.api_patch.unwrap()["Mode"]["ReplicatedJob"]["TotalCompletions"],
        9
    );
    assert_golden("replicated_job", &rendered.yaml);
}

#[test]
fn job_with_ports_or_restart_is_rejected() {
    let ports = settings(
        json!({"mode": {"GlobalJob": {}}, "endpoint_spec": {"Ports": [{"TargetPort": 80, "PublishMode": "host"}]}}),
    );
    assert!(render(&input(), &ports).is_err());
    let restart = settings(json!({"mode": {"GlobalJob": {}}, "restart_policy": {"Condition": "any"}}));
    assert!(render(&input(), &restart).is_err());
}

#[test]
fn database_cannot_render_global() {
    let mut input = input();
    input.context.is_database = true;
    assert!(render(&input, &settings(json!({"mode": {"Global": {}}}))).is_err());
}

#[test]
fn placement_with_preferences_matches_golden() {
    let settings = settings(json!({"placement": {
        "Constraints": ["node.role==worker", "node.labels.zone!=a"],
        "Preferences": [{"Spread": {"SpreadDescriptor": "node.labels.zone"}}],
        "MaxReplicas": 1,
        "Platforms": [{"Architecture": "amd64", "OS": "linux"}],
    }}));
    assert_golden("placement", &yaml(&input(), &settings));
}

#[test]
fn full_option_set_matches_golden() {
    let mut input = input();
    input.command = vec!["serve".into(), "--port=8080".into()];
    input.environment = BTreeMap::from([("RUST_LOG".into(), "info".into())]);
    let settings = settings(json!({
        "mode": {"Replicated": {"Replicas": 4}},
        "placement": {"Constraints": ["node.role==worker"], "MaxReplicas": 2},
        "update_config": {"Parallelism": 2, "Delay": 10_000_000_000u64, "FailureAction": "pause", "Monitor": 90_000_000_000u64, "MaxFailureRatio": 0.25, "Order": "stop-first"},
        "rollback_config": {"Parallelism": 0, "Order": "stop-first"},
        "restart_policy": {"Condition": "on-failure", "Delay": 5_000_000_000u64, "MaxAttempts": 3, "Window": 120_000_000_000u64},
        "healthcheck": {"Test": ["CMD-SHELL", "curl -f localhost || exit 1"], "Interval": 30_000_000_000u64, "Timeout": 5_000_000_000u64, "StartPeriod": 60_000_000_000u64, "Retries": 3},
        "labels": {"team": "core"},
        "networks": [{"Target": "backend", "Aliases": ["api"], "DriverOpts": {"encrypted": "true"}}],
        "stop_grace_period": 45_000_000_000u64,
        "endpoint_spec": {"Mode": "vip", "Ports": [{"TargetPort": 8080, "PublishedPort": 9090, "Protocol": "tcp", "PublishMode": "ingress"}]},
        "log_driver": {"Name": "json-file", "Options": {"max-size": "10m"}},
        "ulimits": [{"Name": "nofile", "Soft": 1024, "Hard": 4096}],
        "resources": {"Limits": {"NanoCPUs": 1_500_000_000u64, "MemoryBytes": 536_870_912u64}, "Reservations": {"NanoCPUs": 250_000_000u64, "MemoryBytes": 134_217_728u64}},
    }));
    let rendered = render(&input, &settings).unwrap();
    assert_eq!(rendered.api_patch.as_ref().unwrap()["Networks"][0]["Target"], "backend");
    let doc = parsed(&rendered.yaml);
    assert_eq!(doc["services"]["app"]["deploy"]["resources"]["limits"]["cpus"], "1.5");
    assert_eq!(
        doc["services"]["app"]["deploy"]["resources"]["reservations"]["cpus"],
        "0.25"
    );
    assert_eq!(doc["services"]["app"]["stop_grace_period"], "45s");
    assert_eq!(doc["services"]["app"]["deploy"]["update_config"]["monitor"], "1m30s");
    assert_eq!(doc["services"]["app"]["ulimits"]["nofile"]["hard"], 4096);
    assert_eq!(doc["services"]["app"]["healthcheck"]["start_period"], "1m");
    assert_golden("full", &rendered.yaml);
}

#[test]
fn healthcheck_none_renders_disable() {
    let doc = parsed(&yaml(&input(), &settings(json!({"healthcheck": {"Test": ["NONE"]}}))));
    assert_eq!(doc["services"]["app"]["healthcheck"]["disable"], true);
}

#[test]
fn invalid_settings_and_digest_surface_field_errors() {
    let errors = render(&input(), &settings(json!({"labels": {"openoxide.x": "1"}}))).unwrap_err();
    assert_eq!(errors[0].field, "labels");
    let mut bad = input();
    bad.image_digest = Some("nope");
    assert_eq!(render(&bad, &SwarmSettings::default()).unwrap_err()[0].field, "image");
}

#[test]
fn resource_limits_and_reservations_render_as_strings() {
    let resources = json!({"resources": {
        "Limits": {"NanoCPUs": 2_000_000_000u64, "MemoryBytes": 1_073_741_824u64},
        "Reservations": {"NanoCPUs": 500_000_000u64, "MemoryBytes": 6_291_457u64},
    }});
    for image in ["nginx:1.27", "postgres:16"] {
        let mut input = input();
        input.image = image;
        let doc = parsed(&yaml(&input, &settings(resources.clone())));
        let deploy = &doc["services"]["app"]["deploy"]["resources"];
        assert_eq!(deploy["limits"]["cpus"], "2");
        assert_eq!(deploy["limits"]["memory"], "1g");
        assert_eq!(deploy["reservations"]["cpus"], "0.5");
        assert_eq!(deploy["reservations"]["memory"], "6291457b");
    }
}

#[test]
fn memory_uses_the_largest_exact_unit() {
    let memory = |bytes: u64| {
        let doc = parsed(&yaml(
            &input(),
            &settings(json!({"resources": {"Limits": {"MemoryBytes": bytes}}})),
        ));
        doc["services"]["app"]["deploy"]["resources"]["limits"]["memory"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(memory(536_870_912), "512m");
    assert_eq!(memory(6_291_456), "6m");
    assert_eq!(memory(6_291_500), "6291500b");
}

#[test]
fn a_named_volume_is_declared_at_the_top_level_and_a_bind_mount_is_not() {
    let mut input = input();
    input.mounts = vec![
        Mount::Volume {
            name: "redis-data".into(),
            target: "/data".into(),
            read_only: false,
        },
        Mount::Bind {
            source: "/srv/x".into(),
            target: "/x".into(),
            read_only: false,
        },
    ];
    let doc = parsed(&yaml(&input, &SwarmSettings::default()));

    assert_eq!(doc["volumes"]["redis-data"]["name"], "redis-data");
    assert_eq!(doc["volumes"].as_mapping().unwrap().len(), 1);

    input.mounts.clear();
    assert!(parsed(&yaml(&input, &SwarmSettings::default()))["volumes"].is_null());
}
