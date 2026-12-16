use app::jobs::DeployService;
use app::jobs::deploy_service::{
    DeployPlan, Publish, Readiness, compose_service_names, merge_env, plan_deploy, readiness,
};
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, Deployment, DeploymentStatus, Environment, GitProvider, Project,
    Registry, Schedule, Server, Service, ServiceBackup, ServiceDomain, ServiceKind, ServiceMount, ServicePort,
    ServiceRedirect, ServiceStatus, SshKey, User,
};
use app::services::containers::{self, LiveContainer};
use laravel::http::{StatusCode, client};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn user_can_manage_project_services(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Service Owner",
        email: "services@example.com",
        password: "password123",
    })
    .await?;

    let other = create!(User {
        name: "Other User",
        email: "other-services@example.com",
        password: "password123",
    })
    .await?;

    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "svc-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");

    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    app.post("/servers")
        .acting_as(&user)
        .form([
            ("name", "svc-node"),
            ("host", "10.0.0.10"),
            ("port", "22"),
            ("username", "root"),
            ("ssh_key_id", &key.id.to_string()),
        ])
        .await
        .assert_redirect_to("/servers");

    let server = Server::query()
        .filter(Server::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    app.post("/projects")
        .acting_as(&user)
        .json(serde_json::json!({ "name": "core-app", "description": "Services" }))
        .await
        .assert_redirect_to("/projects");

    let project = Project::query()
        .filter(Project::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    app.get(format!("/projects/{}", project.id))
        .acting_as(&user)
        .await
        .assert_ok();

    let response = app
        .post(format!("/projects/{}/services", project.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "server_id": server.id,
            "name": "web-api",
            "kind": "app",
            "runtime": "go",
            "repo_url": "https://github.com/org/api.git",
            "branch": "main",
            "dockerfile_path": "Dockerfile",
            "port": 3000,
            "domain": "api.example.com",
            "env_vars": "PORT=3000"
        }))
        .await;

    let service = Service::query()
        .filter(Service::project_id.eq(project.id))
        .first()
        .await?
        .expect("service should exist");
    response.assert_redirect_to(format!("/services/{}", service.id));

    assert_eq!(service.name, "web-api");
    assert_eq!(service.kind, ServiceKind::App);
    assert_eq!(service.build_type.as_deref(), Some("RAILPACK"));
    assert_eq!(service.runtime.as_deref(), Some("go"));
    assert_eq!(service.port, 3000);

    // Service detail page authorization & rendering
    app.get(format!("/services/{}", service.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    app.get(format!("/services/{}", service.id))
        .acting_as(&user)
        .await
        .assert_ok();

    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "server_id": server.id,
            "name": "web-api-v2",
            "kind": "app",
            "repo_url": "https://github.com/org/api.git",
            "branch": "release",
            "dockerfile_path": "Dockerfile.prod",
            "port": 8080,
            "domain": "v2.example.com",
            "env_vars": "",
            "source_type": "GITHUB",
            "build_type": "DOCKERFILE",
            "build_path": "/apps/api",
            "docker_context_path": ".",
            "replicas": 3,
            "healthcheck_path": "/up",
            "healthcheck_interval": 15,
            "custom_networks": "mesh-net",
            "detach_default_network": true
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let updated = Service::find(service.id).await?.unwrap();
    assert_eq!(updated.name, "web-api-v2");
    assert_eq!(updated.branch, "release");
    assert_eq!(updated.port, 8080);
    assert_eq!(updated.source_type.as_deref(), Some("GITHUB"));
    assert_eq!(updated.build_type.as_deref(), Some("DOCKERFILE"));
    assert_eq!(updated.replicas, 3);
    assert_eq!(updated.healthcheck_path.as_deref(), Some("/up"));
    assert_eq!(updated.healthcheck_interval, 15);
    assert!(updated.detach_default_network);

    // Domains
    app.post(format!("/services/{}/domains", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "host": "https://not a host" }))
        .await
        .assert_invalid(&["host"]);

    app.post(format!("/services/{}/domains", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "host": "edge.example.com",
            "path": "/v2",
            "port": 8080,
            "https": true,
            "certificate_type": "letsencrypt",
            "strip_path": true
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let domain = ServiceDomain::query()
        .filter(ServiceDomain::service_id.eq(service.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(domain.host, "edge.example.com");
    assert!(domain.strip_path);

    for (field, value) in [
        ("path", serde_json::json!("v2")),
        ("path", serde_json::json!("/")),
        ("internal_path", serde_json::json!("inner")),
        ("certificate_type", serde_json::json!("custom")),
        ("custom_entrypoint", serde_json::json!("two words")),
        ("middlewares", serde_json::json!(["a,b"])),
    ] {
        let mut body = serde_json::json!({
            "host": "edge.example.com",
            "path": "/v2",
            "https": true,
            "strip_path": true,
        });
        body[field] = value.clone();
        // Some rules are reported on the input that completes them.
        let reported = match field {
            "path" if value == "/" => "strip_path",
            "certificate_type" => "custom_cert_resolver",
            field => field,
        };
        app.patch(format!("/service-domains/{}", domain.id))
            .acting_as(&user)
            .json(body)
            .await
            .assert_invalid(&[reported]);
    }

    app.patch(format!("/service-domains/{}", domain.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "host": "edge.example.com",
            "path": "/v2",
            "https": true,
            "certificate_type": "custom",
            "custom_cert_resolver": "myresolver",
            "custom_entrypoint": "internal",
            "internal_path": "/inner",
            "middlewares": ["auth@file", "rate-limit@file"],
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let domain = ServiceDomain::find_or_fail(domain.id).await?;
    assert_eq!(domain.internal_path.as_deref(), Some("/inner"));
    assert_eq!(domain.custom_cert_resolver.as_deref(), Some("myresolver"));
    assert_eq!(domain.custom_entrypoint.as_deref(), Some("internal"));
    assert_eq!(domain.middlewares.as_deref(), Some("auth@file,rate-limit@file"));

    app.delete(format!("/service-domains/{}", domain.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    app.delete(format!("/service-domains/{}", domain.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    // Ports
    app.post(format!("/services/{}/ports", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "published_port": 8443,
            "target_port": 8080,
            "protocol": "TCP",
            "publish_mode": "HOST"
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let port = ServicePort::query()
        .filter(ServicePort::service_id.eq(service.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(port.published_port, 8443);

    app.patch(format!("/service-ports/{}", port.id))
        .acting_as(&other)
        .json(serde_json::json!({ "published_port": 9000, "target_port": 80, "protocol": "UDP" }))
        .await
        .assert_forbidden();
    app.patch(format!("/service-ports/{}", port.id))
        .acting_as(&user)
        .json(serde_json::json!({ "published_port": 9000, "target_port": 80, "protocol": "UDP" }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    let port = ServicePort::find_or_fail(port.id).await?;
    assert_eq!(
        (port.published_port, port.target_port, port.protocol.as_str()),
        (9000, 80, "UDP")
    );

    app.delete(format!("/service-ports/{}", port.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    // Mounts
    app.post(format!("/services/{}/mounts", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "mount_type": "volume",
            "source": "api-data",
            "target": "/var/lib/api",
            "read_only": false
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let mount = ServiceMount::query()
        .filter(ServiceMount::service_id.eq(service.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(mount.target, "/var/lib/api");

    app.delete(format!("/service-mounts/{}", mount.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    // Redirects
    app.post(format!("/services/{}/redirects", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "regex": "^https://www\\.(.*)",
            "replacement": "https://$1",
            "permanent": true
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let redirect_row = ServiceRedirect::query()
        .filter(ServiceRedirect::service_id.eq(service.id))
        .first()
        .await?
        .unwrap();

    app.delete(format!("/service-redirects/{}", redirect_row.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    // Backups
    app.post(format!("/services/{}/backups", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "nightly",
            "volume_name": "api-data",
            "cron_expression": "0 2 * * *",
            "keep_latest": 7,
            "enabled": true
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let backup = ServiceBackup::query()
        .filter(ServiceBackup::service_id.eq(service.id))
        .first()
        .await?
        .unwrap();

    // Without a server and destination nothing can run, so the run must not claim success.
    app.post(format!("/service-backups/{}/run", backup.id))
        .acting_as(&user)
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(ServiceBackup::find_or_fail(backup.id).await?.last_status, None);

    app.delete(format!("/service-backups/{}", backup.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    // Service Schedules
    app.post(format!("/services/{}/schedules", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "svc-cron",
            "cron_expression": "*/5 * * * *",
            "command": "echo ok",
            "enabled": true
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let sched = Schedule::query()
        .filter(Schedule::service_id.eq(service.id))
        .first()
        .await?
        .unwrap();

    app.patch(format!("/services/{}/schedules/{}/enabled", service.id, sched.id))
        .acting_as(&user)
        .json(serde_json::json!({ "enabled": false }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let sibling = create!(Service {
        project_id: project.id,
        name: "sibling",
    })
    .await?;
    let foreign = format!("/services/{}/schedules/{}", sibling.id, sched.id);
    app.patch(format!("{foreign}/enabled"))
        .acting_as(&user)
        .json(serde_json::json!({ "enabled": true }))
        .await
        .assert_not_found();
    app.post(format!("{foreign}/run"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.delete(foreign).acting_as(&user).await.assert_not_found();
    assert!(!Schedule::find_or_fail(sched.id).await?.enabled);

    app.delete(format!("/services/{}/schedules/{}", service.id, sched.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    // Webhook rotation
    let wh_res = app
        .post(format!("/services/{}/webhook/rotate", service.id))
        .acting_as(&user)
        .await;
    wh_res.assert_ok();

    // Clear deployments
    app.delete(format!("/services/{}/deployments", service.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    // Delete service
    app.delete(format!("/services/{}", service.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    app.delete(format!("/services/{}", service.id))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/projects/{}", project.id));

    assert!(Service::find(service.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn creating_an_empty_app_or_compose_stack_opens_its_page(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Stack Owner",
        email: "stacks@example.com",
        password: "password123",
    })
    .await?;

    app.post("/projects")
        .acting_as(&user)
        .json(serde_json::json!({ "name": "stacks" }))
        .await
        .assert_redirect_to("/projects");

    let project = Project::query()
        .filter(Project::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    for (name, kind) in [("web", ServiceKind::App), ("stack", ServiceKind::Compose)] {
        let response = app
            .post(format!("/projects/{}/services", project.id))
            .acting_as(&user)
            .json(serde_json::json!({ "name": name, "kind": kind }))
            .await;

        let service = Service::query()
            .filter(Service::project_id.eq(project.id))
            .filter(Service::name.eq(name))
            .first()
            .await?
            .expect("service should exist");

        response.assert_redirect_to(format!("/services/{}", service.id));
        assert_eq!(service.branch, "main");
        assert!(service.auto_deploy);
        assert_eq!(
            service.compose_type.as_deref(),
            (kind == ServiceKind::Compose).then_some("DOCKER-COMPOSE")
        );
    }

    Ok(())
}

#[laravel::test]
async fn services_cannot_reference_another_users_records(app: Application) -> laravel::Result<()> {
    let (user, project) = owner_with_project("owner@example.com").await?;
    let (other, other_project) = owner_with_project("other@example.com").await?;

    let environment = create!(Environment {
        project_id: other_project.id,
        name: "production",
    })
    .await?;
    let git_provider = create!(GitProvider {
        user_id: other.id,
        name: "theirs",
        provider_type: "github",
        config_json: &std::collections::BTreeMap::new(),
        configured: false,
    })
    .await?;
    let registry = create!(Registry {
        user_id: other.id,
        name: "theirs",
        registry_url: "registry.example.com",
        username: "them",
        password: "secret",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
    })
    .await?;

    for (field, id) in [
        ("environment_id", environment.id),
        ("git_provider_id", git_provider.id),
        ("registry_id", registry.id),
    ] {
        let mut body = serde_json::json!({ "name": "intruder", "kind": "app" });
        body[field] = id.into();

        app.post(format!("/projects/{}/services", project.id))
            .acting_as(&user)
            .json(&body)
            .await
            .assert_invalid(&[field]);
        app.patch(format!("/services/{}", service.id))
            .acting_as(&user)
            .json(&body)
            .await
            .assert_invalid(&[field]);
    }

    app.post(format!("/projects/{}/services/template", project.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "intruder",
            "template_id": "any",
            "environment_id": environment.id,
        }))
        .await
        .assert_invalid(&["environment_id"]);

    assert_eq!(
        Service::query()
            .filter(Service::project_id.eq(project.id))
            .count()
            .await?,
        1
    );
    assert_eq!(Service::find(service.id).await?.unwrap().name, "web");

    Ok(())
}

#[laravel::test]
async fn updating_a_service_only_writes_the_fields_sent(app: Application) -> laravel::Result<()> {
    let (user, project) = owner_with_project("owner@example.com").await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
        branch: "release",
        description: Some("kept"),
        domain: Some("web.example.com"),
        external_port: Some(5432),
        replicas: 2,
        db_password_encrypted: Some("secret"),
        env_vars_encrypted: Some("A=1"),
    })
    .await?;
    let url = format!("/services/{}", service.id);

    app.patch(&url)
        .acting_as(&user)
        .json(serde_json::json!({ "replicas": 99, "db_password": "" }))
        .await
        .assert_redirect_to(&url);

    let updated = Service::find(service.id).await?.unwrap();
    assert_eq!(updated.replicas, 10);
    assert_eq!(updated.name, "web");
    assert_eq!(updated.branch, "release");
    assert_eq!(updated.description.as_deref(), Some("kept"));
    assert_eq!(updated.external_port, Some(5432));
    assert_eq!(updated.db_password_encrypted.unwrap().to_string(), "secret");

    app.patch(&url)
        .acting_as(&user)
        .json(serde_json::json!({
            "branch": "",
            "domain": "",
            "env_vars": "",
            "clear_external_port": true,
            "db_password": "  rotated  ",
        }))
        .await
        .assert_redirect_to(&url);

    let updated = Service::find(service.id).await?.unwrap();
    assert_eq!(updated.branch, "main");
    assert_eq!(updated.domain, None);
    assert!(updated.env_vars_encrypted.is_none());
    assert_eq!(updated.external_port, None);
    assert_eq!(updated.db_password_encrypted.unwrap().to_string(), "rotated");

    Ok(())
}

async fn owner_with_project(email: &str) -> laravel::Result<(User, Project)> {
    let user = create!(User {
        name: "Owner",
        email: email,
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "core",
        slug: "core",
    })
    .await?;

    Ok((user, project))
}

#[laravel::test]
async fn database_plans_use_each_engines_data_directory_and_stay_private(_app: Application) -> laravel::Result<()> {
    let (_, project) = owner_with_project("plans@example.com").await?;

    for (kind, image, path, port) in [
        ("postgres", "postgres:17", "/var/lib/postgresql/data", 5432),
        ("postgres", "postgres:18-alpine", "/var/lib/postgresql", 5432),
        ("mysql", "mysql:8", "/var/lib/mysql", 3306),
        ("mariadb", "mariadb:11", "/var/lib/mysql", 3306),
        ("mongodb", "mongo:7", "/data/db", 27017),
        ("redis", "redis:7", "/data", 6379),
    ] {
        let service = create!(Service {
            project_id: project.id,
            name: format!("{kind}-{port}-{}", image.len()),
            kind: ServiceKind::Database,
            db_kind: Some(kind),
            image: Some(image),
            db_name: Some("shop"),
            db_user: Some("shop"),
            db_password_encrypted: Some("s3cret"),
            port: 15000,
        })
        .await?;

        let Ok(DeployPlan::Database { container, .. }) = plan_deploy(&service, "", 7) else {
            panic!("{kind} should plan a database");
        };
        assert_eq!(container.mount.expect("data is persisted").1, path);
        assert_eq!(
            container.publish,
            Publish {
                host_ip: Some("127.0.0.1"),
                host: 15000,
                container: port,
            }
        );
        let configured = container.env.values().chain(&container.command).any(|v| v == "s3cret");
        assert!(configured, "{kind} should receive its password");
    }
    Ok(())
}

#[laravel::test]
async fn configured_resource_limits_reach_the_container_plan(_app: Application) -> laravel::Result<()> {
    let (_, project) = owner_with_project("limits@example.com").await?;
    let mut service = create!(Service {
        project_id: project.id,
        name: "cache",
        kind: ServiceKind::Database,
        db_kind: Some("redis"),
        memory_limit: Some("512m"),
        cpu_limit: Some("0.5"),
        port: 16379,
    })
    .await?;

    let Ok(DeployPlan::Database { container, .. }) = plan_deploy(&service, "", 1) else {
        panic!("should plan a database");
    };
    assert_eq!(container.memory.map(|m| m.to_string()).as_deref(), Some("512m"));
    assert_eq!(container.cpus.map(|c| c.to_string()).as_deref(), Some("0.50"));

    service.memory_limit = Some(String::new());
    service.cpu_limit = None;
    let Ok(DeployPlan::Database { container, .. }) = plan_deploy(&service, "", 2) else {
        panic!("should plan a database");
    };
    assert!(container.memory.is_none() && container.cpus.is_none());

    service.memory_limit = Some("lots".to_string());
    assert!(plan_deploy(&service, "", 3).is_err());
    Ok(())
}

#[test]
fn service_variables_override_shared_ones_and_readiness_needs_a_live_container() {
    assert_eq!(merge_env(Some("A=1"), Some("A=2")), "A=1\nA=2");
    assert_eq!(merge_env(None, Some("A=2")), "A=2");

    assert_eq!(readiness("running|0|healthy\n"), Readiness::Healthy);
    assert_eq!(readiness("running|0|"), Readiness::Running);
    assert_eq!(readiness("running|0|starting"), Readiness::Starting);
    assert!(matches!(readiness("running|2|"), Readiness::Failed(_)));
    assert!(matches!(readiness("exited|0|"), Readiness::Failed(_)));
}

#[laravel::test]
async fn containers_cannot_be_operated_during_a_deployment_or_without_a_server(
    app: Application,
) -> laravel::Result<()> {
    let (user, project) = owner_with_project("busy@example.com").await?;
    let server = create!(Server {
        user_id: user.id,
        name: "busy-node",
        host: "10.0.0.11",
    })
    .await?;
    let busy = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "busy",
    })
    .await?;
    create!(Deployment {
        service_id: busy.id,
        status: DeploymentStatus::Running,
    })
    .await?;
    let homeless = create!(Service {
        project_id: project.id,
        name: "homeless",
    })
    .await?;

    for url in [
        format!("/services/{}/stop", busy.id),
        format!("/services/{}/restart", busy.id),
        format!("/services/{}/stop", homeless.id),
    ] {
        app.post(url).acting_as(&user).await.assert_status(StatusCode::CONFLICT);
    }
    Ok(())
}

#[test]
fn compose_service_names_come_only_from_the_services_map() {
    let yaml =
        "services:\n  web:\n    image: nginx\n  db.primary_1: {}\n  --all: {}\n  'a b': {}\nvolumes:\n  data: {}\n";
    assert_eq!(compose_service_names(yaml), ["web", "db.primary_1"]);
    assert!(compose_service_names("services: [web]").is_empty());
    assert!(compose_service_names(": not yaml").is_empty());
}

#[laravel::test]
async fn a_terminal_only_targets_services_declared_by_the_stack(app: Application) -> laravel::Result<()> {
    let (user, project) = owner_with_project("compose-terminal@example.com").await?;
    let server = create!(Server {
        user_id: user.id,
        name: "compose-node",
        host: "10.0.0.12",
    })
    .await?;
    let stack = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "stack",
        kind: ServiceKind::Compose,
        compose_yaml: Some("services:\n  web:\n    image: nginx\n  db:\n    image: postgres\n"),
        container_id: Some("recorded"),
    })
    .await?;
    let single = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "single",
    })
    .await?;

    for (service, name) in [
        (&stack, "openoxide-traefik"),
        (&stack, "--all"),
        (&stack, "web db"),
        (&single, "web"),
    ] {
        app.post(format!("/services/{}/terminal", service.id))
            .acting_as(&user)
            .json(serde_json::json!({ "service_name": name }))
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }

    // A declared service is looked up on the host (unreachable here) instead of using the recorded id.
    let response = app
        .post(format!("/services/{}/terminal", stack.id))
        .acting_as(&user)
        .json(serde_json::json!({ "service_name": "db" }))
        .await;
    response.assert_status(StatusCode::BAD_GATEWAY);
    assert_eq!(response.json()["code"], "remote_failed");
    Ok(())
}

#[test]
fn live_containers_are_matched_to_their_service() {
    let app = LiveContainer::parse("/openoxide-svc-4|||running|2026-12-07T10:00:00.5Z|536870912").unwrap();
    assert_eq!(
        (app.service_id, app.service.as_deref(), app.mem_limit),
        (4, None, 536_870_912)
    );
    assert_eq!(app.started_at.as_deref(), Some("2026-12-07T10:00:00.5Z"));

    let stopped =
        LiveContainer::parse("/shop-redis-1|/opt/openoxide/compose/9|redis|exited|2026-12-07T10:00:00Z|0").unwrap();
    assert_eq!((stopped.service_id, stopped.service.as_deref()), (9, Some("redis")));
    assert_eq!(stopped.started_at, None);

    assert!(LiveContainer::parse("/openoxide-traefik|||running|2026-12-07T10:00:00Z|0").is_none());
}

#[laravel::test]
async fn live_containers_are_only_visible_to_the_server_owner(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_with_project("owner@example.com").await?;
    let (stranger, _) = owner_with_project("stranger@example.com").await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "live-node",
        host: "10.0.0.12",
    })
    .await?;

    app.get(format!("/servers/{}/containers", server.id))
        .acting_as(&stranger)
        .await
        .assert_status(StatusCode::FORBIDDEN);
    Ok(())
}

fn app_with_reverb() -> Application {
    app::testing::configure()
        .with_envs([
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "panel"),
            ("REVERB_APP_KEY", "key"),
            ("REVERB_APP_SECRET", "secret"),
        ])
        .create()
}

#[laravel::test(app = app_with_reverb)]
async fn containers_are_only_sampled_for_a_subscribed_channel() {
    let _http = client::fake()
        .with("*channels/private-servers.1?*", json!({ "occupied": true }))
        .with("*channels/private-servers.2?*", json!({ "occupied": false }))
        .with("*", client::failed_connection());

    assert!(containers::has_viewers(1).await);
    assert!(!containers::has_viewers(2).await);
    assert!(!containers::has_viewers(3).await);
}

#[laravel::test]
async fn containers_are_not_sampled_without_reverb(_app: Application) {
    assert!(!containers::has_viewers(1).await);
}

#[laravel::test]
async fn polling_tabs_share_one_container_sample(app: Application) -> laravel::Result<()> {
    let (owner, _) = owner_with_project("poller@example.com").await?;
    let mut server = create!(Server {
        user_id: owner.id,
        name: "mailbox-node",
        host: "10.0.0.13",
    })
    .await?;
    update!(server {
        agent_status: AgentStatus::Connected,
        last_heartbeat_at: Some(laravel::now()),
    })
    .await?;

    // Stands in for the web process that owns the host link: the host has no containers.
    let answer = async {
        loop {
            if let Some(mut command) = AgentCommand::query()
                .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
                .first()
                .await?
            {
                update!(command {
                    status: AgentCommandStatus::Succeeded,
                    exit_code: Some(0),
                    finished_at: Some(laravel::now()),
                })
                .await?;
                return Ok::<_, laravel::Error>(());
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    let url = format!("/servers/{}/containers", server.id);
    let (first, answered) = tokio::join!(app.get(&url).acting_as(&owner), answer);
    answered?;
    first.assert_ok();
    app.get(&url).acting_as(&owner).await.assert_ok();

    assert_eq!(AgentCommand::query().count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn deploying_a_service_returns_to_the_page_that_queued_it(app: Application) -> laravel::Result<()> {
    let (user, project) = owner_with_project("deploy-return@example.com").await?;
    let server = create!(Server {
        user_id: user.id,
        name: "deployment-node",
        host: "10.0.0.12",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "app",
    })
    .await?;
    let queue = laravel::queue::fake();
    let deploy_url = format!("/services/{}/deploy", service.id);
    let project_url = format!("/projects/{}", project.id);
    let service_url = format!("/services/{}?tab=Deployments", service.id);

    let response = app
        .post(&deploy_url)
        .acting_as(&user)
        .from(&project_url)
        .form([("request_id", "deploy-return")])
        .await;

    let deployment = Deployment::query()
        .filter(Deployment::service_id.eq(service.id))
        .first_or_fail()
        .await?;
    let status = format!("Deployment #{} queued.", deployment.id);
    response
        .assert_redirect_to(&project_url)
        .assert_session_has("status", &status);

    app.post(&deploy_url)
        .acting_as(&user)
        .from(&service_url)
        .form([("request_id", "deploy-return")])
        .await
        .assert_redirect_to(&service_url)
        .assert_session_has("status", &status);

    queue.assert_pushed_times::<DeployService>(1);
    app.get(&project_url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("ProjectShow")
        .equals("services.0.has_active_deployment", true);
    app.get(format!("/deployments/{}", deployment.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("DeploymentShow")
        .equals("deployment.id", deployment.id);

    app.post(format!("/deployments/{}/cancel", deployment.id))
        .acting_as(&user)
        .from(&project_url)
        .await
        .assert_redirect_to(&project_url);
    app.get(&project_url)
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("ProjectShow")
        .equals("services.0.has_active_deployment", false);

    Ok(())
}

#[laravel::test]
async fn deploying_a_service_without_a_server_is_refused_before_queueing(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "No Server",
        email: "no-server@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "unplaced",
        slug: "unplaced",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "redis-db",
        kind: ServiceKind::Database,
        branch: "main",
    })
    .await?;

    for url in [
        format!("/services/{}/deploy", service.id),
        format!("/api/v1/services/{}/deploy", service.id),
    ] {
        app.post(url)
            .acting_as(&user)
            .json(serde_json::json!({}))
            .await
            .assert_status(StatusCode::CONFLICT);
    }

    assert!(
        !Deployment::query()
            .filter(Deployment::service_id.eq(service.id))
            .exists()
            .await?
    );
    Ok(())
}

#[laravel::test]
async fn a_compose_service_can_change_its_type_source_and_server(app: Application) -> laravel::Result<()> {
    let (user, project) = owner_with_project("owner@example.com").await?;
    let server = create!(Server {
        user_id: user.id,
        name: "edge",
        host: "203.0.113.7",
    })
    .await?;

    app.post(format!("/projects/{}/services", project.id))
        .acting_as(&user)
        .json(serde_json::json!({ "name": "stack", "kind": "compose" }))
        .await;
    let service = Service::query()
        .filter(Service::project_id.eq(project.id))
        .first()
        .await?
        .expect("service should exist");

    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "compose_type": "STACK",
            "source_type": "GIT",
            "repo_url": "https://example.com/org/stack.git",
            "build_path": "deploy/compose.yml",
            "server_id": server.id,
            "auto_deploy": false
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let updated = Service::find(service.id).await?.unwrap();
    assert_eq!(updated.compose_type.as_deref(), Some("STACK"));
    assert_eq!(updated.source_type.as_deref(), Some("GIT"));
    assert_eq!(updated.build_path.as_deref(), Some("deploy/compose.yml"));
    assert_eq!(updated.server_id, Some(server.id));
    assert!(!updated.auto_deploy);

    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "compose_type": "DOCKER-COMPOSE",
            "source_type": "RAW",
            "compose_yaml": "services:\n  web:\n    image: nginx:alpine\n"
        }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    let updated = Service::find(service.id).await?.unwrap();
    assert_eq!(updated.compose_type.as_deref(), Some("DOCKER-COMPOSE"));
    assert_eq!(updated.source_type.as_deref(), Some("RAW"));
    assert!(updated.compose_yaml.unwrap().contains("nginx:alpine"));

    Ok(())
}

#[laravel::test]
async fn a_bad_memory_limit_or_compose_file_is_refused_on_save(app: Application) -> laravel::Result<()> {
    let (user, project) = owner_with_project("save-checks@example.com").await?;
    let service = create!(Service {
        project_id: project.id,
        name: "stack",
        kind: ServiceKind::Compose,
        branch: "main",
    })
    .await?;

    for (body, field) in [
        (json!({ "memory_limit": "lots" }), "memory_limit"),
        (json!({ "compose_yaml": "services: [unclosed" }), "compose_yaml"),
        (json!({ "compose_yaml": "volumes: {}" }), "compose_yaml"),
    ] {
        app.patch(format!("/services/{}", service.id))
            .acting_as(&user)
            .json(body)
            .await
            .assert_invalid(&[field]);
    }

    let saved = Service::find_or_fail(service.id).await?;
    assert!(saved.memory_limit.is_none() && saved.compose_yaml.is_none());

    Ok(())
}

#[laravel::test]
async fn a_deployed_service_is_kept_when_its_host_cannot_be_cleared(app: Application) -> laravel::Result<()> {
    let (user, project) = owner_with_project("keep-on-failure@example.com").await?;
    let server = create!(Server {
        user_id: user.id,
        name: "unreachable",
        host: "127.0.0.1",
        port: 1,
        username: "root",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        kind: ServiceKind::App,
        branch: "main",
        status: ServiceStatus::Running,
    })
    .await?;

    app.delete(format!("/services/{}", service.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    app.delete(format!("/projects/{}", project.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(Service::find(service.id).await?.is_some());
    assert!(Project::find(project.id).await?.is_some());

    Ok(())
}
