//! The proxy's generated files: today's `traefik.yml` stays byte-for-byte what existing servers
//! already hold, and Swarm mode only adds to it.

use app::services::agent::types::{
    SWARM_INTERNAL_NETWORK, SWARM_NETWORK, render_legacy_traefik_config, render_traefik_config,
};
use app::services::swarm_stacks::{PanelStack, assert_host_ports, render_traefik_stack, stack_file};
use serde_json::{Value, json};

const HTTP_ONLY: &str = r#"api:
  dashboard: false

log:
  level: INFO

accessLog:
  filePath: "/etc/traefik/logs/access.log"
  format: json
  bufferingSize: 100
  fields:
    defaultMode: keep
    headers:
      defaultMode: drop
      names:
        User-Agent: keep
        Referer: keep
        CF-IPCountry: keep
        X-Forwarded-For: keep
        X-Real-Ip: keep

entryPoints:
  web:
    address: ":80"

providers:
  docker:
    endpoint: "unix:///var/run/docker.sock"
    exposedByDefault: false
    network: "openoxide"
  file:
    directory: "/etc/traefik/dynamic"
    watch: true
"#;

const SWARM_PROVIDER: &str = r#"  swarm:
    endpoint: "unix:///var/run/docker.sock"
    exposedByDefault: false
    network: "openoxide-swarm"
    watch: true
"#;

#[test]
fn the_plain_config_is_unchanged_for_servers_that_never_use_swarm() {
    assert_eq!(render_traefik_config(None, false, false, false), HTTP_ONLY);

    let secure = render_traefik_config(Some("ops@example.com"), true, true, false);
    let expected = HTTP_ONLY.replace(
        "    address: \":80\"\n",
        "    address: \":80\"\n    http:\n      redirections:\n        entryPoint:\n          to: websecure\n          scheme: https\n  websecure:\n    address: \":443\"\n",
    ) + "\ncertificatesResolvers:\n  letsencrypt:\n    acme:\n      email: \"ops@example.com\"\n      storage: \"/etc/traefik/acme.json\"\n      httpChallenge:\n        entryPoint: web\n";
    assert_eq!(secure, expected);

    // Let's Encrypt works without an email, so the resolver stays.
    let no_email = render_traefik_config(None, true, false, false);
    assert!(no_email.ends_with(
        "\ncertificatesResolvers:\n  letsencrypt:\n    acme:\n      storage: \"/etc/traefik/acme.json\"\n      httpChallenge:\n        entryPoint: web\n"
    ));
    assert!(!no_email.contains("swarm:"));
}

#[test]
fn swarm_mode_only_adds_the_swarm_provider_after_the_file_provider() {
    for (email, https, redirect) in [
        (None, false, false),
        (Some("ops@example.com"), true, true),
        (None, true, false),
        (Some("ops@example.com"), true, false),
    ] {
        let plain = render_traefik_config(email, https, redirect, false);
        let swarm = render_traefik_config(email, https, redirect, true);
        let file_provider = "  file:\n    directory: \"/etc/traefik/dynamic\"\n    watch: true\n";

        assert_eq!(
            swarm,
            plain.replace(file_provider, &format!("{file_provider}{SWARM_PROVIDER}"))
        );
        assert!(swarm.contains(&format!("network: \"{SWARM_NETWORK}\"")));
    }
}

#[test]
fn the_legacy_config_never_gets_the_swarm_provider() {
    assert!(!render_legacy_traefik_config(None, true, true).contains("swarm"));
}

fn yaml(text: &str) -> Value {
    serde_yaml_ng::from_str(text).expect("generated stacks are valid YAML")
}

#[test]
fn the_traefik_stack_binds_80_and_443_in_host_mode_on_a_manager() {
    let stack = yaml(&render_traefik_stack(false));
    let traefik = &stack["services"]["traefik"];

    assert_eq!(traefik["image"], "traefik:v3");
    assert_eq!(traefik["deploy"]["replicas"], 1);
    assert_eq!(
        traefik["deploy"]["placement"]["constraints"],
        json!(["node.role == manager"])
    );
    assert_eq!(traefik["deploy"]["update_config"]["order"], "stop-first");
    let ports = traefik["ports"].as_array().unwrap();
    assert_eq!(ports.len(), 3);
    assert!(ports.iter().all(|port| port["mode"] == "host"));
    assert_eq!(traefik["networks"], json!([SWARM_NETWORK]));
    assert_eq!(stack["networks"][SWARM_NETWORK]["external"], true);
    assert_eq!(
        stack_file("openoxide-traefik"),
        "/opt/openoxide/stacks/openoxide-traefik/stack.yml"
    );

    let edge = yaml(&render_traefik_stack(true));
    assert_eq!(
        edge["services"]["traefik"]["deploy"]["placement"]["constraints"],
        json!(["node.role == manager", "node.labels.openoxide.edge == true"])
    );
}

#[test]
fn published_ports_must_be_the_three_host_mode_ports() {
    let port = |protocol: &str, number: u16, mode: &str| json!({ "Protocol": protocol, "TargetPort": number, "PublishedPort": number, "PublishMode": mode });
    let all = [
        port("tcp", 80, "host"),
        port("tcp", 443, "host"),
        port("udp", 443, "host"),
    ];
    assert!(assert_host_ports(&all).is_ok());

    let ingress = [
        port("tcp", 80, "host"),
        port("tcp", 443, "ingress"),
        port("udp", 443, "host"),
    ];
    assert!(assert_host_ports(&ingress).unwrap_err().contains("443/tcp"));
    assert!(assert_host_ports(&all[..2]).unwrap_err().contains("443/udp"));
    assert!(assert_host_ports(&[]).is_err());
}

fn panel() -> Value {
    yaml(
        &PanelStack {
            image: "dubeyanand/openoxide@sha256:abc",
            domain: Some("panel.example.com"),
            https: true,
        }
        .render(),
    )
}

#[test]
fn the_panel_stack_keeps_sqlite_on_a_manager_volume_and_stops_the_old_task_first() {
    let stack = panel();
    let panel = &stack["services"]["panel"];

    assert_eq!(stack["services"].as_object().unwrap().len(), 1);
    assert!(stack["networks"].get(SWARM_INTERNAL_NETWORK).is_none());
    assert_eq!(stack["volumes"]["storage"]["name"], "openoxide-storage");
    assert!(
        panel["volumes"]
            .as_array()
            .unwrap()
            .contains(&json!("storage:/app/storage"))
    );
    assert_eq!(
        panel["deploy"]["placement"]["constraints"],
        json!(["node.role == manager"])
    );
    assert_eq!(panel["deploy"]["update_config"]["order"], "stop-first");
    assert_eq!(panel["deploy"]["update_config"]["failure_action"], "rollback");
    assert_eq!(panel["deploy"]["rollback_config"]["order"], "stop-first");
    assert_eq!(panel["networks"], json!([SWARM_NETWORK]));
    assert_eq!(panel["environment"]["DB_CONNECTION"], "sqlite");
    assert_eq!(
        panel["environment"]["DATABASE_URL"],
        "sqlite:///app/storage/database.sqlite"
    );
    assert_eq!(panel["environment"]["OPENOXIDE_SWARM"], "true");
    assert_eq!(
        panel["environment"]["OPENOXIDE_CURRENT_HOST"],
        "${OPENOXIDE_CURRENT_HOST:-}"
    );
    assert_eq!(
        panel["environment"]["OPENOXIDE_CURRENT_HOST_KEY"],
        "${OPENOXIDE_CURRENT_HOST_KEY:-}"
    );
    assert!(panel["volumes"].as_array().unwrap().contains(&json!(
        "${OPENOXIDE_LOCAL_SSH_DIR:-./local-ssh}:/run/openoxide/local-ssh:ro"
    )));
    // Host ports cannot be bound by the old and the new task at once.
    assert!(
        panel["ports"]
            .as_array()
            .unwrap()
            .iter()
            .all(|port| port["mode"] == "host")
    );
    assert_eq!(
        panel["deploy"]["labels"]["traefik.http.routers.openoxide-panel.rule"],
        "Host(`panel.example.com`)"
    );
    assert_eq!(
        panel["deploy"]["labels"]["traefik.http.routers.openoxide-panel.tls.certresolver"],
        "letsencrypt"
    );
}

#[test]
fn no_secret_value_is_written_into_a_stack() {
    let stack = panel();
    let env = &stack["services"]["panel"]["environment"];
    assert_eq!(env["APP_KEY_FILE"], "/run/secrets/openoxide_app_key");
    assert!(env.get("APP_KEY").is_none());
    assert!(env.get("REVERB_APP_SECRET").is_none());
    assert!(env.get("DB_PASSWORD").is_none());
}

#[test]
fn the_panel_stack_interpolates_the_address_settings_from_the_env_file() {
    let stack = panel();
    let environment = &stack["services"]["panel"]["environment"];

    for (key, expected) in [
        ("APP_URL", "${APP_URL:-http://localhost:8000}"),
        ("REVERB_HOST", "${REVERB_HOST:-localhost}"),
        ("OPENOXIDE_PUBLIC_IP", "${OPENOXIDE_PUBLIC_IP:-}"),
        ("OPENOXIDE_CURRENT_HOST_PORT", "${OPENOXIDE_CURRENT_HOST_PORT:-22}"),
        ("OPENOXIDE_CURRENT_HOST_USER", "${OPENOXIDE_CURRENT_HOST_USER:-root}"),
    ] {
        assert_eq!(environment[key], expected, "{key}");
    }
}

#[test]
fn the_installer_passes_env_values_through_sudo_to_stack_deploy() {
    let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/install.sh")).unwrap();

    assert!(script.contains("deploy=(sudo env \"${env_args[@]}\""));
    assert!(!script.contains(". ./.env\n    set +a"));
}
