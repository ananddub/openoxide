use super::*;
use crate::utils::builder::spec::{
    ApplicationSpec, BasicAuthSpec, MountSpec, PortSpec, RedirectSpec, ResourceSpec, SourceSpec,
};

pub(crate) fn spec() -> ApplicationSpec {
    ApplicationSpec {
        app_name: "api".into(),
        stack_name: "prod".into(),
        source: SourceSpec::Docker {
            image: "api:1".into(),
            registry: None,
        },
        build: None,
        work_directory: "/tmp/api".into(),
        image: "api:1".into(),
        image_registry: None,
        environment: BTreeMap::from([("PORT".into(), "3000".into())]),
        build_args: BTreeMap::new(),
        build_secrets: BTreeMap::new(),
        command: None,
        args: vec![],
        replicas: 2,
        networks: vec!["openoxide-network".into()],
        mounts: vec![MountSpec {
            kind: MountKind::Volume,
            source: "api-data".into(),
            target: "/data".into(),
            read_only: false,
            content: None,
        }],
        patches: vec![],
        ports: vec![],
        redirects: vec![],
        basic_auth: vec![],
        middlewares: vec![],
        domains: vec![],
        resources: ResourceSpec {
            memory_limit: Some("512M".into()),
            ..Default::default()
        },
        healthcheck: None,
        placement_constraints: vec!["node.role==worker".into()],
        stop_grace_period: Some("15s".into()),
    }
}

#[test]
fn stack_yaml_contains_reconciled_deployment_config() {
    let yaml = serde_yaml::to_string(&stack_spec(&spec())).unwrap();
    assert!(yaml.contains("replicas: 2"));
    assert!(yaml.contains("openoxide-network"));
    assert!(yaml.contains("node.role==worker"));
    assert!(yaml.contains("failure_action: rollback"));
    assert!(yaml.contains("source: api-data"));
}

#[test]
fn stack_yaml_contains_application_ports_and_security_middlewares() {
    let mut value = spec();
    value.ports.push(PortSpec {
        target: 3000,
        published: 8080,
        protocol: "tcp".into(),
        mode: "host".into(),
    });
    value.redirects.push(RedirectSpec {
        key: "1".into(),
        regex: "^https://old.example/(.*)".into(),
        replacement: "https://new.example/$1".into(),
        permanent: true,
    });
    value.basic_auth.push(BasicAuthSpec {
        username: "admin".into(),
        password_hash: "$2b$12$example".into(),
    });
    value.domains.push(crate::utils::builder::spec::DomainSpec {
        key: "1".into(),
        host: "example.test".into(),
        https: false,
        port: 3000,
        service_name: None,
        path: "/".into(),
        internal_path: "/".into(),
        strip_path: false,
        entrypoint: None,
        certificate_type: "NONE".into(),
        custom_cert_resolver: None,
        middlewares: vec![],
    });

    let yaml = serde_yaml::to_string(&stack_spec(&value)).unwrap();
    assert!(yaml.contains("published: 8080"));
    assert!(yaml.contains("redirectregex.regex"));
    assert!(yaml.contains("basicauth.users=admin:$$2b$$12$$example"));
}

#[test]
fn final_application_labels_are_unique_by_key() {
    let labels = reconcile_labels([
        "traefik.enable=true".into(),
        "traefik.http.routers.one.rule=Host(`one.test`)".into(),
        "traefik.enable=true".into(),
        "traefik.http.routers.two.rule=Host(`two.test`)".into(),
    ]);
    assert_eq!(
        labels
            .iter()
            .filter(|label| label.starts_with("traefik.enable="))
            .count(),
        1
    );
    assert_eq!(labels.len(), 3);
}
