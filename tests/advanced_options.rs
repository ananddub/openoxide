use app::jobs::SyncRoutes;
use app::jobs::deploy_service::{DeployPlan, plan_deploy};
use app::models::CertificateType;
use app::models::{
    Project, Server, Service, ServiceDomain, ServiceKind, ServiceMount, ServicePort, ServiceRedirect, ServiceSecurity,
    User, VaultProvider,
};
use app::services::deploy::{Healthcheck, apply_options, stack_env};
use app::services::routing::{self, Access};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use os::docker::DockerCli;

async fn service(kind: ServiceKind) -> laravel::Result<(User, Service)> {
    let user = create!(User {
        name: "Advanced",
        email: "advanced@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.2",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "advanced",
        slug: "advanced",
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        kind: kind,
        repo_url: Some("https://example.com/web.git"),
        branch: "main",
        port: 3000,
    })
    .await?;
    Ok((user, Service::find_or_fail(service.id).await?))
}

#[laravel::test]
async fn application_settings_reach_the_container_plan(_app: Application) -> laravel::Result<()> {
    let (_, mut service) = service(ServiceKind::App).await?;
    service.start_command = Some("node server.js".to_string());
    service.command_args = Some("--port 3000".to_string());
    service.restart_policy = Some("always".to_string());
    service.stop_grace_period = Some(20);
    service.container_labels = Some("team=core".to_string());
    service.healthcheck_command = Some("curl -f http://localhost".to_string());
    service.custom_networks = Some("backend, cache".to_string());
    let port = create!(ServicePort {
        service_id: service.id,
        published_port: 5353,
        target_port: 53,
        protocol: "UDP",
        publish_mode: "HOST",
    })
    .await?;
    let file = create!(ServiceMount {
        service_id: service.id,
        mount_type: "file",
        source: "app.conf",
        target: "/etc/app.conf",
        content: Some("debug = false"),
        read_only: true,
    })
    .await?;

    let mut plan = plan_deploy(&service, "", 1).map_err(laravel::Error::msg)?;
    apply_options(&mut plan, &service, &[port], std::slice::from_ref(&file)).map_err(laravel::Error::msg)?;
    let DeployPlan::App { container, .. } = plan else {
        panic!("should plan an application");
    };

    assert_eq!(container.command, ["node", "server.js", "--port", "3000"]);
    let options = container.options;
    assert_eq!(options.ports[0].to_string(), "5353:53/udp");
    let path = format!("/opt/openoxide/mounts/{}/{}", service.id, file.id);
    assert_eq!(options.mounts[0].to_string(), format!("{path}:/etc/app.conf:ro"));
    assert_eq!(options.files, [(path, "debug = false".to_string())]);
    assert_eq!(options.stop_timeout, Some(20));
    assert_eq!(options.labels, [("team".to_string(), "core".to_string())]);
    assert_eq!(options.networks, ["backend", "cache"]);
    assert_eq!(
        options.healthcheck,
        Some(Healthcheck {
            command: "curl -f http://localhost".to_string(),
            interval: 30,
            timeout: 10,
            retries: 3,
        })
    );
    Ok(())
}

#[laravel::test]
async fn compose_type_and_command_shape_the_deploy(_app: Application) -> laravel::Result<()> {
    let (_, mut service) = service(ServiceKind::Compose).await?;
    let compose = |service: &Service| match plan_deploy(service, "", 1) {
        Ok(DeployPlan::Compose(plan)) => Ok(plan),
        Ok(_) => Err("not a compose plan".to_string()),
        Err(error) => Err(error),
    };

    service.start_command = Some("docker compose up -d --force-recreate".to_string());
    let plan = compose(&service).map_err(laravel::Error::msg)?;
    assert!(!plan.stack);
    assert_eq!(plan.command, ["up", "-d", "--force-recreate"]);

    for refused in ["up -d && rm -rf /", "-p other up", "--project-name=other up"] {
        service.start_command = Some(refused.to_string());
        assert!(compose(&service).is_err(), "{refused}");
    }

    service.compose_type = Some("STACK".to_string());
    service.start_command = Some("--resolve-image never".to_string());
    let plan = compose(&service).map_err(laravel::Error::msg)?;
    assert!(plan.stack);
    assert_eq!(plan.command, ["--resolve-image", "never"]);
    service.start_command = Some("up -d".to_string());
    assert!(compose(&service).is_err());
    Ok(())
}

#[test]
fn stack_deploy_and_custom_compose_commands_are_built_as_arguments() {
    let docker = DockerCli::new();
    let deploy = docker
        .stacks()
        .deploy("7")
        .compose_file("/opt/openoxide/compose/7/docker-compose.yml")
        .prune()
        .with_registry_auth();
    assert_eq!(
        deploy.argv(),
        [
            "stack",
            "deploy",
            "--compose-file",
            "/opt/openoxide/compose/7/docker-compose.yml",
            "--prune",
            "--with-registry-auth",
            "7",
        ]
    );

    let compose = docker.compose();
    let custom = compose.custom(["up", "-d"]).project("7").file("a.yml");
    assert_eq!(
        custom.argv(),
        ["compose", "--file", "a.yml", "--project-name", "7", "up", "-d"]
    );

    assert_eq!(
        stack_env("TAG=\"1.2\"\n# note\nbad-key=x\nNAME=web"),
        [
            ("NAME".to_string(), "web".to_string()),
            ("TAG".to_string(), "1.2".to_string()),
        ]
    );
}

#[laravel::test]
async fn basic_auth_and_redirects_are_saved_and_routed(app: Application) -> laravel::Result<()> {
    let queue = laravel::queue::fake();
    let (user, service) = service(ServiceKind::App).await?;

    app.post(format!("/services/{}/security", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "username": "admin", "password": "s3cret-pass" }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    app.post(format!("/services/{}/redirects", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "regex": "^http://old/(.*)", "replacement": "http://new/$1" }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    queue.assert_pushed_times::<SyncRoutes>(2);

    let users = ServiceSecurity::query().get().await?;
    assert!(users[0].password_hash.starts_with("$2"), "the proxy verifies bcrypt");

    let original_hash = users[0].password_hash.clone();
    app.patch(format!("/service-security/{}", users[0].id))
        .acting_as(&user)
        .json(serde_json::json!({ "username": "root", "password": "" }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    let renamed = ServiceSecurity::find_or_fail(users[0].id).await?;
    assert_eq!(renamed.username, "root");
    assert_eq!(renamed.password_hash, original_hash, "blank password keeps the hash");
    app.patch(format!("/service-security/{}", users[0].id))
        .acting_as(&user)
        .json(serde_json::json!({ "username": "root", "password": "new-secret-pass" }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    assert_ne!(
        ServiceSecurity::find_or_fail(users[0].id).await?.password_hash,
        original_hash
    );
    let redirects = ServiceRedirect::query().get().await?;
    let domain = create!(ServiceDomain {
        service_id: service.id,
        host: "shop.example.com",
        path: "/",
        port: 3000,
        https: false,
        certificate_type: CertificateType::None,
        strip_path: false,
    })
    .await?;
    let config = routing::render(
        service.id,
        &[(&domain, "web".to_string())],
        &Access {
            redirects: &redirects,
            users: &users,
        },
    )
    .expect("a route");
    assert!(config.contains("basicAuth"));
    assert!(config.contains("admin:$2"));
    assert!(config.contains("redirectRegex"));
    Ok(())
}

#[laravel::test]
async fn invalid_advanced_settings_are_refused(app: Application) -> laravel::Result<()> {
    let (user, mut service) = service(ServiceKind::Compose).await?;

    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "restart_policy": "sometimes" }))
        .await
        .assert_invalid(&["restart_policy"]);
    app.post(format!("/services/{}/mounts", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "mount_type": "bind", "source": "/data", "target": "/data" }))
        .await
        .assert_invalid(&["mount_type"]);
    app.post(format!("/services/{}/mounts", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "mount_type": "file", "source": "../x", "target": "x" }))
        .await
        .assert_invalid(&["source"]);

    update!(service { pull_images: false }).await?;
    app.patch(format!("/services/{}", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "pull_images": true }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    assert!(Service::find_or_fail(service.id).await?.pull_images);
    Ok(())
}

#[laravel::test]
async fn container_env_drops_quotes_export_prefixes_and_inline_comments(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (_user, service) = service(ServiceKind::App).await?;
    let env = "export A=\"x y\"\nB='it''s'\nC=plain # note\nD=pa#ss\nE=\"keep # this\"\nF=a=b\r\n=skipped";

    let DeployPlan::App { container, .. } = plan_deploy(&service, env, 1).map_err(laravel::Error::msg)? else {
        panic!("should plan an application");
    };

    let get = |key: &str| container.env.get(key).map(String::as_str);
    assert_eq!(get("A"), Some("x y"));
    assert_eq!(get("B"), Some("it''s"));
    assert_eq!(get("C"), Some("plain"));
    assert_eq!(get("D"), Some("pa#ss"));
    assert_eq!(get("E"), Some("keep # this"));
    assert_eq!(get("F"), Some("a=b"));
    assert_eq!(container.env.len(), 6);
    Ok(())
}

#[laravel::test]
async fn the_submodule_setting_reaches_the_deploy_plan(app: Application) -> laravel::Result<()> {
    let _ = &app;
    let (_user, mut service) = service(ServiceKind::App).await?;
    let submodules = |service: &Service| match plan_deploy(service, "", 1) {
        Ok(DeployPlan::App { submodules, .. }) => submodules,
        other => panic!("should plan an application: {other:?}"),
    };
    assert!(!submodules(&service));

    update!(service {
        enable_submodules: true
    })
    .await?;
    assert!(submodules(&service));
    Ok(())
}

#[laravel::test]
async fn a_mount_needs_a_real_volume_name_and_its_own_container_path(app: Application) -> laravel::Result<()> {
    let (user, service) = service(ServiceKind::App).await?;
    let url = format!("/services/{}/mounts", service.id);
    let volume = |source: &str| serde_json::json!({ "mount_type": "volume", "source": source, "target": "/data" });

    app.post(&url)
        .acting_as(&user)
        .json(volume("/var/data"))
        .await
        .assert_invalid(&["source"]);
    app.post(&url)
        .acting_as(&user)
        .json(volume("app_data"))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));
    app.post(&url)
        .acting_as(&user)
        .json(volume("other_data"))
        .await
        .assert_invalid(&["target"]);

    Ok(())
}

#[laravel::test]
async fn resolved_vault_secrets_reach_the_container_exactly_as_stored(app: Application) -> laravel::Result<()> {
    use app::services::vault::resolve_references;

    let user = create!(User {
        name: "Vault Env",
        email: "vault-env@example.com",
        password: "password123",
    })
    .await?;
    create!(VaultProvider {
        user_id: user.id,
        name: "prod",
        provider_type: "HASHICORP",
        api_url: Some("http://vault.test:8200/"),
        auth_token: "root-token",
        namespace: None::<String>,
        config_json: Some(r#"{"mount":"kv"}"#),
    })
    .await?;
    let _http = laravel::http::client::fake()
        .with(
            "vault.test:8200/v1/kv/data/a",
            serde_json::json!({"data": {"data": {"v": "abc 123 #x"}}}),
        )
        .with(
            "vault.test:8200/v1/kv/data/b",
            serde_json::json!({"data": {"data": {"v": "\"quoted\""}}}),
        )
        .with(
            "vault.test:8200/v1/kv/data/c",
            serde_json::json!({"data": {"data": {"v": "it's"}}}),
        );
    let (_owner, service) = service(ServiceKind::App).await?;

    let env = "A=${{vault.prod.a:v}}\nB=${{vault.prod.b:v}}\nC=\"${{vault.prod.c:v}}\"\nD=plain # note";
    let (text, _) = resolve_references(user.id, env).await.map_err(laravel::Error::msg)?;
    let DeployPlan::App { container, .. } = plan_deploy(&service, &text, 1).map_err(laravel::Error::msg)? else {
        panic!("should plan an application");
    };

    let get = |key: &str| container.env.get(key).map(String::as_str);
    assert_eq!(get("A"), Some("abc 123 #x"));
    assert_eq!(get("B"), Some("\"quoted\""));
    assert_eq!(get("C"), Some("it's"));
    assert_eq!(get("D"), Some("plain"));
    Ok(())
}
