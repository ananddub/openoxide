use super::*;
use crate::utils::builder::{
    compose::spec::{ComposeSource, ComposeSpec},
    spec::DomainSpec,
};
use std::collections::BTreeMap;

#[test]
fn injects_stack_labels_on_service_deploy() {
    let mut doc: Value = serde_yaml::from_str(
        r#"
services:
  web:
    image: nginx
"#,
    )
    .unwrap();
    inject_domain_labels(&mut doc, &spec(ComposeRuntime::Stack)).unwrap();
    let out = serde_yaml::to_string(&doc).unwrap();
    assert!(out.contains("traefik.enable=true"));
    assert!(out.contains("traefik.docker.network=openoxide-network"));
    assert!(out.contains("traefik.http.routers.site-1.tls.certresolver=letsencrypt"));
    assert!(out.contains("openoxide-network"));
}

#[test]
fn injects_compose_labels_on_service_labels() {
    let mut doc: Value = serde_yaml::from_str(
        r#"
services:
  web:
    image: nginx
"#,
    )
    .unwrap();
    inject_domain_labels(&mut doc, &spec(ComposeRuntime::Compose)).unwrap();
    let out = serde_yaml::to_string(&doc).unwrap();
    assert!(out.contains("traefik.docker.network=openoxide-network"));
    assert!(out.contains("traefik.http.services.site-1.loadbalancer.server.port=3000"));
}

#[test]
fn injects_service_networks_without_domains() {
    let mut spec = spec(ComposeRuntime::Compose);
    spec.domains.clear();
    spec.service_networks = vec![crate::utils::builder::compose::spec::ComposeServiceNetworkSpec {
        service_name: "web".into(),
        networks: vec!["private-net".into()],
    }];

    let out = inject_compose_yaml_labels(
        r#"
services:
  web:
    image: nginx
"#,
        &spec,
    )
    .unwrap();

    assert!(out.contains("private-net"));
    assert!(out.contains("external: true"));
    assert!(!out.contains("traefik.enable=true"));
}

fn spec(runtime: ComposeRuntime) -> ComposeSpec {
    ComposeSpec {
        app_name: "site".into(),
        stack_name: "site".into(),
        source: ComposeSource::Raw { content: String::new() },
        runtime,
        work_directory: "/tmp/site".into(),
        compose_path: "/tmp/site/compose.yml".into(),
        rendered_stack_file: "/tmp/site/rendered.yml".into(),
        env_file: "/tmp/site/.env".into(),
        environment: BTreeMap::new(),
        mounts: vec![],
        patches: vec![],
        domains: vec![DomainSpec {
            key: "1".into(),
            host: "site.example.com".into(),
            https: true,
            port: 3000,
            service_name: Some("web".into()),
            path: "/".into(),
            internal_path: "/".into(),
            strip_path: false,
            entrypoint: None,
            certificate_type: "LETSENCRYPT".into(),
            custom_cert_resolver: None,
            middlewares: vec![],
        }],
        service_networks: vec![],
        randomize: false,
        suffix: String::new(),
        isolated_deployment: false,
        isolated_deployments_volume: false,
        command: None,
    }
}
