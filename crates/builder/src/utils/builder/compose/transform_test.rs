use super::*;

const SOURCE: &str = r#"
services:
  api:
    depends_on: [db]
    volumes: [data:/data]
    networks: [backend, openoxide-network]
    configs: [app-config]
    secrets: [db-password]
  db:
    volumes: [data:/var/lib/data]
volumes:
  data: {}
networks:
  backend: {}
  openoxide-network:
    external: true
configs:
  app-config: {file: ./app.conf}
secrets:
  db-password: {file: ./password}
"#;

#[test]
fn randomize_updates_roots_and_service_references() {
    let output = transform_compose(SOURCE, Some("abc123"), None, false).unwrap();
    assert!(output.contains("api-abc123:"));
    assert!(output.contains("db-abc123"));
    assert!(output.contains("data-abc123:/data"));
    assert!(output.contains("backend-abc123"));
    assert!(output.contains("openoxide-network"));
    assert!(output.contains("app-config-abc123"));
    assert!(output.contains("db-password-abc123"));
}

#[test]
fn isolation_attaches_external_network_and_optionally_namespaces_volumes() {
    let output = transform_compose(SOURCE, None, Some("project-one"), true).unwrap();
    assert!(output.contains("name: project-one"));
    assert!(output.contains("external: true"));
    assert!(output.contains("data-project-one:/data"));
}

#[test]
fn service_removal_cleans_dependency_references() {
    let output = remove_service(SOURCE, "db").unwrap();
    let value: Value = serde_yaml::from_str(&output).unwrap();
    let services = value["services"].as_mapping().unwrap();
    assert!(!services.contains_key(Value::String("db".into())));
    assert_eq!(value["services"]["api"]["depends_on"].as_sequence().unwrap().len(), 0);
}
