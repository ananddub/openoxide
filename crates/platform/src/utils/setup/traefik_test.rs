use super::*;
#[test]
fn config_uses_selected_network_ports_and_acme() {
    let config = SetupConfig {
        http_port: 8080,
        acme_email: "ops@example.com".into(),
        ..Default::default()
    };
    let yaml = static_config(&config);
    let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml).expect("static config is valid yaml");
    assert_eq!(
        parsed["providers"]["docker"]["network"].as_str(),
        Some("openoxide-network")
    );
    assert_eq!(parsed["entryPoints"]["web"]["address"].as_str(), Some(":8080"));
    assert_eq!(
        parsed["certificatesResolvers"]["letsencrypt"]["acme"]["email"].as_str(),
        Some("ops@example.com")
    );
    assert!(parsed["api"].is_null());
    assert!(parsed["metrics"]["prometheus"].is_mapping());
    assert_eq!(parsed["accessLog"]["format"].as_str(), Some("json"));
    assert_eq!(
        parsed["accessLog"]["filePath"].as_str(),
        Some("/etc/openoxide/traefik/logs/access.log")
    );
    assert_eq!(
        parsed["accessLog"]["fields"]["headers"]["names"]["CF-IPCountry"].as_str(),
        Some("keep")
    );
    assert_eq!(parsed["global"]["sendAnonymousUsage"].as_bool(), Some(false));
    assert_eq!(
        parsed["entryPoints"]["websecure"]["http"]["tls"]["certResolver"].as_str(),
        Some("letsencrypt")
    );
    let middlewares: serde_yaml::Value =
        serde_yaml::from_str(&default_middlewares()).expect("middlewares are valid yaml");
    assert_eq!(
        middlewares["http"]["middlewares"]["redirect-to-https"]["redirectScheme"]["scheme"].as_str(),
        Some("https")
    );
}

#[test]
fn hostile_values_cannot_forge_yaml_structure() {
    // A network name containing YAML syntax must serialize as a scalar,
    // never as extra keys or nested structure.
    let config = SetupConfig {
        network_name: "net:\n  fake: true".into(),
        ..Default::default()
    };
    let yaml = static_config(&config);
    let parsed: serde_yaml::Value = serde_yaml::from_str(&yaml).expect("valid yaml");
    assert_eq!(
        parsed["providers"]["docker"]["network"].as_str().unwrap(),
        "net:\n  fake: true"
    );
}
