use app::jobs::deploy_service::{DeployPlan, plan_deploy};
use app::models::{Project, Service, ServiceKind, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use os::docker::core::Port;

async fn libsql() -> laravel::Result<(User, Project, Service)> {
    let user = create!(User {
        name: "Owner",
        email: "libsql@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "edge",
        slug: "edge",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "edge-db",
        kind: ServiceKind::Database,
        db_kind: Some("libsql"),
        port: 18080,
    })
    .await?;
    Ok((user, project, Service::find_or_fail(service.id).await?))
}

fn container(service: &Service) -> app::jobs::deploy_service::ContainerPlan {
    match plan_deploy(service, "", 1) {
        Ok(DeployPlan::Database { container, .. }) => container,
        other => panic!("expected a database plan, got {other:?}"),
    }
}

#[laravel::test]
async fn a_standalone_libsql_runs_sqld_through_a_shell_with_its_ports(_app: Application) -> laravel::Result<()> {
    let (_, _, mut service) = libsql().await?;
    assert_eq!(service.sqld_node, "standalone");

    let plan = container(&service);
    assert_eq!(plan.image, "ghcr.io/tursodatabase/libsql-server:v0.24.32");
    assert_eq!(plan.entrypoint, Some("/bin/sh"));
    assert_eq!(plan.command[0], "-c");
    assert_eq!(
        plan.command[1],
        "sqld --db-path iku.db --http-listen-addr 0.0.0.0:8080 --grpc-listen-addr 0.0.0.0:5001 --admin-listen-addr 0.0.0.0:5000"
    );
    assert_eq!(plan.env.get("SQLD_NODE").map(String::as_str), Some("standalone"));
    assert!(!plan.env.contains_key("SQLD_HTTP_AUTH") && !plan.env.contains_key("SQLD_PRIMARY_URL"));
    assert!(plan.options.ports.is_empty());

    service.enable_namespaces = true;
    service.external_grpc_port = Some(15001);
    service.external_admin_port = Some(15000);
    let plan = container(&service);
    assert!(plan.command[1].ends_with(" --enable-namespaces"));
    assert_eq!(plan.options.ports, vec![Port::tcp(15001, 5001), Port::tcp(15000, 5000)]);

    service.start_command = Some("sqld --db-path data.db --enable-namespaces".to_string());
    assert_eq!(
        container(&service).command[1],
        "sqld --db-path data.db --enable-namespaces"
    );
    Ok(())
}

#[laravel::test]
async fn libsql_credentials_become_http_basic_auth(_app: Application) -> laravel::Result<()> {
    let (_, _, mut service) = libsql().await?;
    update!(service {
        db_user: Some("admin"),
        db_password_encrypted: Some("s3cret"),
    })
    .await?;

    // base64("admin:s3cret")
    assert_eq!(
        container(&service).env.get("SQLD_HTTP_AUTH").map(String::as_str),
        Some("basic:YWRtaW46czNjcmV0")
    );
    Ok(())
}

#[laravel::test]
async fn a_replica_needs_a_primary_url_and_only_a_replica_may_have_one(_app: Application) -> laravel::Result<()> {
    let (_, _, mut service) = libsql().await?;

    service.sqld_node = "replica".to_string();
    assert!(plan_deploy(&service, "", 1).is_err());

    service.sqld_primary_url = Some("http://primary:8080".to_string());
    let plan = container(&service);
    assert_eq!(plan.env.get("SQLD_NODE").map(String::as_str), Some("replica"));
    assert_eq!(
        plan.env.get("SQLD_PRIMARY_URL").map(String::as_str),
        Some("http://primary:8080")
    );

    service.sqld_node = "primary".to_string();
    assert!(plan_deploy(&service, "", 1).is_err());

    service.sqld_node = "leader".to_string();
    service.sqld_primary_url = None;
    assert!(plan_deploy(&service, "", 1).is_err());
    Ok(())
}

#[laravel::test]
async fn libsql_settings_are_validated_when_saved(app: Application) -> laravel::Result<()> {
    let (user, _, service) = libsql().await?;

    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "sqld_node": "replica" }))
        .await
        .assert_status(422);
    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "sqld_primary_url": "http://primary:8080" }))
        .await
        .assert_status(422);

    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "sqld_node": "replica",
            "sqld_primary_url": "http://primary:8080",
            "enable_namespaces": true,
            "external_grpc_port": 15001,
            "external_admin_port": 15000,
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let saved = Service::find_or_fail(service.id).await?;
    assert_eq!(saved.sqld_node, "replica");
    assert!(saved.enable_namespaces);
    assert_eq!(
        (saved.external_grpc_port, saved.external_admin_port),
        (Some(15001), Some(15000))
    );

    // Going back to standalone requires dropping the primary at the same time.
    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "sqld_node": "standalone", "sqld_primary_url": "" }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    let saved = Service::find_or_fail(service.id).await?;
    assert_eq!(saved.sqld_node, "standalone");
    assert!(saved.sqld_primary_url.as_deref().is_none_or(str::is_empty));
    Ok(())
}
