use app::models::{Environment, Project, Server, Service, ServiceKind, User};
use app::services::topology::{Address, Edge, EdgeKind, Endpoint, detect_edges, project_edges};
use laravel::model::create;
use laravel::testing::prelude::*;

fn service(id: u64, name: &str, server_id: u64, env: &str) -> Endpoint {
    Endpoint {
        id,
        name: name.to_string(),
        server_id: Some(server_id),
        env: env.to_string(),
        ..Endpoint::default()
    }
}

fn addresses() -> Vec<Address> {
    vec![
        Address {
            server_id: 1,
            hosts: vec!["10.0.0.1".into()],
        },
        Address {
            server_id: 2,
            hosts: vec!["10.0.0.2".into(), "203.0.113.9".into()],
        },
    ]
}

fn only(edges: Vec<Edge>) -> Edge {
    assert_eq!(edges.len(), 1, "{edges:?}");
    edges.into_iter().next().unwrap()
}

#[test]
fn a_connection_url_to_a_service_on_the_same_server_is_internal() {
    let edges = detect_edges(
        &[
            service(1, "api", 1, "DATABASE_URL=postgres://app:hunter2@Main-DB:5432/app"),
            service(2, "main-db", 1, ""),
        ],
        &addresses(),
    );
    let edge = only(edges);
    assert_eq!((edge.source_service_id, edge.target_service_id), (1, 2));
    assert_eq!(edge.kind, EdgeKind::Internal);
    assert_eq!(edge.env_key, "DATABASE_URL");
    assert_eq!(edge.protocol.as_deref(), Some("postgres"));
    assert_eq!(edge.port, Some(5432));
}

#[test]
fn edges_never_carry_the_secret_that_was_read() {
    let edges = detect_edges(
        &[
            service(1, "api", 1, "DATABASE_URL=postgres://app:hunter2@db:5432/app"),
            service(2, "db", 1, ""),
        ],
        &addresses(),
    );
    assert!(!format!("{edges:?}").contains("hunter2"));
}

#[test]
fn a_server_address_with_a_published_port_is_cross_vps() {
    let mut cache = service(2, "cache", 2, "");
    cache.ports = vec![6379];
    let edge = only(detect_edges(
        &[service(1, "api", 1, "REDIS_URL=redis://10.0.0.2:6379/0"), cache],
        &addresses(),
    ));
    assert_eq!(edge.kind, EdgeKind::CrossVps);
    assert_eq!((edge.source_server_id, edge.target_server_id), (Some(1), Some(2)));
    assert_eq!(edge.protocol.as_deref(), Some("redis"));
}

#[test]
fn an_address_on_an_unpublished_port_matches_nothing() {
    let mut cache = service(2, "cache", 2, "");
    cache.ports = vec![6379];
    assert!(
        detect_edges(
            &[service(1, "api", 1, "REDIS_URL=redis://10.0.0.2:7000"), cache],
            &addresses()
        )
        .is_empty()
    );
}

#[test]
fn a_domain_of_another_service_is_followed() {
    let mut web = service(2, "web", 2, "");
    web.domains = vec!["app.example.com".into()];
    let edge = only(detect_edges(
        &[service(1, "worker", 1, "API_BASE=https://app.example.com/v1"), web],
        &addresses(),
    ));
    assert_eq!(edge.kind, EdgeKind::CrossVps);
    assert_eq!(edge.env_key, "API_BASE");
}

#[test]
fn host_and_port_variables_are_read_together() {
    let mut db = service(2, "db", 1, "");
    db.container_names = vec!["postgres".into()];
    let edge = only(detect_edges(
        &[service(1, "api", 1, "DB_HOST=postgres\nDB_PORT=5432"), db],
        &addresses(),
    ));
    assert_eq!((edge.env_key.as_str(), edge.port), ("DB_HOST", Some(5432)));
}

#[test]
fn service_references_name_their_target() {
    let edge = only(detect_edges(
        &[
            service(1, "api", 1, "DB=${{ db.DATABASE_URL }}"),
            service(2, "db", 2, ""),
        ],
        &addresses(),
    ));
    assert_eq!(edge.kind, EdgeKind::CrossVps);
}

#[test]
fn vault_references_and_self_references_are_ignored() {
    let edges = detect_edges(
        &[
            service(1, "api", 1, "TOKEN=${{vault.main/key}}\nSELF_URL=http://api:3000"),
            service(2, "db", 1, ""),
        ],
        &addresses(),
    );
    assert!(edges.is_empty());
}

#[test]
fn loopback_only_reaches_services_on_the_same_server() {
    let mut local = service(2, "cache", 1, "");
    local.ports = vec![6379];
    let mut remote = service(3, "other", 2, "");
    remote.ports = vec![6379];
    let edge = only(detect_edges(
        &[service(1, "api", 1, "REDIS_URL=redis://localhost:6379"), local, remote],
        &addresses(),
    ));
    assert_eq!((edge.target_service_id, edge.kind), (2, EdgeKind::Internal));
}

#[test]
fn the_same_variable_yields_one_edge_per_target() {
    let edges = detect_edges(
        &[
            service(1, "api", 1, "A=http://db:1\nB=http://db:2"),
            service(2, "db", 1, ""),
        ],
        &addresses(),
    );
    assert_eq!(edges.len(), 2);
}

#[laravel::test]
async fn stored_services_reach_each_other_through_the_servers_public_ip(_app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Owner",
        email: "topology@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "stack",
        slug: "stack",
    })
    .await?;
    let environment = create!(Environment {
        project_id: project.id,
        name: "production",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "host.docker.internal",
        public_ip: Some("203.0.113.9"),
    })
    .await?;
    let app = create!(Service {
        project_id: project.id,
        environment_id: Some(environment.id),
        server_id: Some(server.id),
        name: "web",
        kind: ServiceKind::App,
        env_vars_encrypted: Some(
            "REDIS=redis://203.0.113.9:6379\nPG=postgresql://app:pw@203.0.113.9:5432/app\nMONGODB_URI=mongodb+srv://u:p@cluster.example.net/db"
        ),
    })
    .await?;
    let redis = create!(Service {
        project_id: project.id,
        environment_id: Some(environment.id),
        server_id: Some(server.id),
        name: "redis-db",
        kind: ServiceKind::Database,
        db_kind: Some("redis"),
        external_port: Some(6379),
    })
    .await?;
    let postgres = create!(Service {
        project_id: project.id,
        environment_id: Some(environment.id),
        server_id: Some(server.id),
        name: "postgres-db",
        kind: ServiceKind::Database,
        db_kind: Some("postgres"),
        external_port: Some(5432),
    })
    .await?;

    let services = project.services().get().await?;
    let edges = project_edges(&services, &[server], &[environment]).await?;

    let mut found: Vec<_> = edges
        .iter()
        .map(|edge| (edge.source_service_id, edge.target_service_id, edge.env_key.as_str()))
        .collect();
    found.sort();
    assert_eq!(found, vec![(app.id, redis.id, "REDIS"), (app.id, postgres.id, "PG")]);
    Ok(())
}
