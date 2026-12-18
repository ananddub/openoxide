use super::*;

fn config() -> StaticConfig {
    StaticConfig::new("openoxide", "/etc/traefik/dynamic")
}

#[test]
fn http_only_matches_the_legacy_layout() {
    let yml = config().render();
    assert_eq!(
        yml,
        "api:\n  dashboard: false\n\nlog:\n  level: INFO\n\naccessLog: {}\n\nentryPoints:\n  web:\n    address: \":80\"\n\nproviders:\n  docker:\n    endpoint: \"unix:///var/run/docker.sock\"\n    exposedByDefault: false\n    network: \"openoxide\"\n  file:\n    directory: \"/etc/traefik/dynamic\"\n    watch: true\n"
    );
}

#[test]
fn https_adds_redirect_swarm_and_resolver() {
    let yml = config()
        .access_log(AccessLog::JsonFile("/etc/traefik/logs/access.log".into()))
        .https(true)
        .redirect_to_https(true)
        .swarm_provider("openoxide-swarm")
        .lets_encrypt(Some(" ops@example.com "), "/etc/traefik/acme.json")
        .render();
    assert!(yml.contains("    http:\n      redirections:\n        entryPoint:\n          to: websecure\n          scheme: https\n  websecure:\n    address: \":443\"\n"));
    assert!(yml.contains("  swarm:\n    endpoint: \"unix:///var/run/docker.sock\"\n    exposedByDefault: false\n    network: \"openoxide-swarm\"\n    watch: true\n"));
    assert!(yml.contains("      email: \"ops@example.com\"\n      storage: \"/etc/traefik/acme.json\"\n      httpChallenge:\n        entryPoint: web\n"));
    assert!(yml.contains("accessLog:\n  filePath: \"/etc/traefik/logs/access.log\"\n  format: json\n"));
    assert!(yml.contains("        X-Real-Ip: keep\n\nentryPoints:"));
}

#[test]
fn resolver_without_email_and_https_off() {
    let with = config().https(true).lets_encrypt(Some("  "), "/a.json").render();
    assert!(with.contains("    acme:\n      storage: \"/a.json\"\n"));
    let without = config().redirect_to_https(true).lets_encrypt(None, "/a.json").render();
    assert!(!without.contains("websecure") && !without.contains("certificatesResolvers"));
}

#[test]
fn values_are_escaped() {
    let yml = config().https(true).lets_encrypt(Some("a\"b\\c@x.io"), "/a").render();
    assert!(yml.contains("email: \"a\\\"b\\\\c@x.io\""));
}
