use app::jobs::deploy_service::{ComposeSource, DeployPlan, plan_deploy};
use app::jobs::{DeployService, SyncRoutes};
use app::models::CertificateType;
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, Deployment, DeploymentStatus, GitProvider, Project, Server, Service,
    ServiceDomain, ServiceKind, User,
};
use app::services::deploy::{RepositoryAuth, app_auth, repository_auth};
use app::services::log_files::{self, LogKind};
use app::services::routing;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

async fn live_service(kind: ServiceKind) -> laravel::Result<(User, Service)> {
    let user = create!(User {
        name: "Router",
        email: "router@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.2",
    })
    .await?;
    update!(server {
        agent_status: AgentStatus::Connected,
        last_heartbeat_at: Some(laravel::now()),
        agent_arch: Some("x86_64"),
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "routing",
        slug: "routing",
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "stack",
        kind: kind,
        branch: "main",
        port: 3000,
    })
    .await?;
    Ok((user, Service::find_or_fail(service.id).await?))
}

async fn domain(service: &Service, service_name: Option<&str>) -> laravel::Result<ServiceDomain> {
    let domain = create!(ServiceDomain {
        service_id: service.id,
        host: "shop.example.com",
        path: "/api",
        port: 8080,
        https: true,
        certificate_type: CertificateType::LetsEncrypt,
        strip_path: true,
        service_name: service_name,
    })
    .await?;
    ServiceDomain::find_or_fail(domain.id).await
}

/// Stands in for the agent until `done`, returning every command it was sent.
async fn agent<T>(work: impl Future<Output = T>) -> laravel::Result<(T, Vec<String>)> {
    agent_answering(work, |payload| {
        if payload.contains(r#""ps""#) && payload.contains("json") {
            r#"{"Name":"1-web-1","Service":"web"}"#
        } else {
            "running|0|"
        }
    })
    .await
}

/// Like [`agent`], with `respond` choosing each command's output.
async fn agent_answering<T>(
    work: impl Future<Output = T>,
    respond: fn(&str) -> &'static str,
) -> laravel::Result<(T, Vec<String>)> {
    let answer = async {
        loop {
            let pending = AgentCommand::query()
                .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
                .get()
                .await?;
            for mut command in pending {
                let output = respond(&command.payload);
                let log_path = LogKind::AgentCommand.path(command.id);
                log_files::write(&log_path, &output).await?;
                update!(command {
                    status: AgentCommandStatus::Succeeded,
                    exit_code: Some(0),
                    log_path: Some(log_path.as_str()),
                    finished_at: Some(laravel::now()),
                })
                .await?;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        #[allow(unreachable_code)]
        Ok::<(), laravel::Error>(())
    };
    let result = tokio::select! {
        result = work => result,
        stopped = answer => {
            stopped?;
            unreachable!()
        }
    };
    let commands = AgentCommand::query().order_by(AgentCommand::id.asc()).get().await?;
    Ok((result, commands.into_iter().map(|command| command.payload).collect()))
}

fn find<'a>(commands: &'a [String], needles: &[&str]) -> &'a String {
    commands
        .iter()
        .find(|command| needles.iter().all(|needle| command.contains(needle)))
        .unwrap_or_else(|| panic!("no command with {needles:?} in {commands:#?}"))
}

#[laravel::test]
async fn domains_render_as_https_routers_for_their_container(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let domain = domain(&service, None).await?;

    let config = routing::render(
        service.id,
        &[(&domain, "openoxide-svc-1".to_string())],
        &Default::default(),
    )
    .unwrap();

    for expected in [
        "Host(`shop.example.com`)",
        "PathPrefix(`/api`)",
        "certResolver: letsencrypt",
        "stripPrefix",
        "redirectScheme",
        "http://openoxide-svc-1:8080",
    ] {
        assert!(config.contains(expected), "{expected} missing from {config}");
    }
    Ok(())
}

#[laravel::test]
async fn https_redirect_router_leaves_acme_http_challenge_alone(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let domain = domain(&service, None).await?;
    let config = routing::render(service.id, &[(&domain, "web".to_string())], &Default::default()).unwrap();

    assert!(config.contains("redirectScheme"), "{config}");
    assert!(
        config.contains("!PathPrefix(`/.well-known/acme-challenge/`)"),
        "{config}"
    );
    Ok(())
}

#[laravel::test]
async fn custom_resolver_entrypoint_and_middlewares_reach_the_router(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let mut domain = domain(&service, None).await?;
    domain.certificate_type = CertificateType::Custom;
    domain.custom_cert_resolver = Some("myresolver".to_string());
    domain.middlewares = Some("auth@file".to_string());
    let route = |domain: &ServiceDomain| {
        routing::render(service.id, &[(domain, "web".to_string())], &Default::default()).unwrap()
    };

    let config = route(&domain);
    assert!(config.contains("certResolver: myresolver"), "{config}");
    assert!(config.contains("auth@file"), "{config}");
    assert!(config.contains("redirectScheme"), "{config}");

    domain.custom_entrypoint = Some("internal".to_string());
    let config = route(&domain);
    assert!(config.contains("- internal"), "{config}");
    assert!(
        !config.contains("websecure") && !config.contains("redirectScheme"),
        "{config}"
    );
    Ok(())
}

#[laravel::test]
async fn an_internal_path_is_added_before_the_request_reaches_the_container(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let mut domain = domain(&service, None).await?;
    domain.internal_path = Some("/inner".to_string());

    let config = routing::render(
        service.id,
        &[(&domain, "openoxide-svc-1".to_string())],
        &Default::default(),
    )
    .unwrap();

    assert!(config.contains("addPrefix"), "{config}");
    assert!(config.contains("prefix: /inner"), "{config}");
    Ok(())
}

#[laravel::test]
async fn a_messy_internal_path_is_cleaned_before_it_is_added(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let mut domain = domain(&service, None).await?;
    let render = |domain: &ServiceDomain| {
        routing::render(service.id, &[(domain, "web".to_string())], &Default::default()).unwrap()
    };

    domain.internal_path = Some(" //inner///v1/ ".to_string());
    assert!(render(&domain).contains("prefix: /inner/v1\n"), "{}", render(&domain));

    domain.internal_path = Some("//".to_string());
    assert!(!render(&domain).contains("addPrefix"), "{}", render(&domain));
    Ok(())
}

#[laravel::test]
async fn a_host_that_would_break_out_of_the_rule_is_dropped(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let mut domain = domain(&service, None).await?;
    domain.host = "a`) || PathPrefix(`/".to_string();

    assert_eq!(
        routing::render(service.id, &[(&domain, "web".to_string())], &Default::default()),
        None
    );
    Ok(())
}

#[laravel::test]
async fn adding_a_domain_queues_a_route_sync(app: Application) -> laravel::Result<()> {
    let (user, service) = live_service(ServiceKind::App).await?;
    let queue = laravel::queue::fake();

    app.post(format!("/services/{}/domains", service.id))
        .acting_as(&user)
        .json(serde_json::json!({ "host": "new.example.com" }))
        .await
        .assert_redirect_to(format!("/services/{}", service.id));

    queue.assert_pushed::<SyncRoutes>();
    Ok(())
}

#[laravel::test]
async fn deploying_a_compose_stack_from_git_routes_its_domain(_app: Application) -> laravel::Result<()> {
    let (_, mut service) = live_service(ServiceKind::Compose).await?;
    update!(service {
        repo_url: Some("https://github.com/acme/stack"),
        build_path: Some("deploy/compose.yml"),
    })
    .await?;
    domain(&service, Some("web")).await?;
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Queued,
    })
    .await?;

    let job = DeployService {
        deployment_id: deployment.id,
    };
    let (result, commands) = agent(job.handle()).await?;
    result?;

    let deployment = Deployment::query().find_or_fail(deployment.id).await?;
    assert_eq!(
        deployment.status,
        DeploymentStatus::Succeeded,
        "{:?}",
        deployment.logs().await
    );
    let file = format!("/opt/openoxide/compose/{}/repo/deploy/compose.yml", service.id);
    find(&commands, &[r#""up""#, "--project-name", "--build", &file]);
    find(&commands, &[r#""network""#, r#""connect""#, "1-web-1"]);
    find(
        &commands,
        &["tee", "traefik/dynamic/openoxide-svc-1.yml", "1-web-1:8080"],
    );
    Ok(())
}

#[laravel::test]
async fn stop_restart_and_logs_address_the_compose_project(app: Application) -> laravel::Result<()> {
    let (user, service) = live_service(ServiceKind::Compose).await?;

    for action in ["stop", "restart"] {
        let request = app.post(format!("/services/{}/{action}", service.id)).acting_as(&user);
        let (response, commands) = agent(async { request.await }).await?;
        response.assert_status(302);
        let quoted = format!(r#""{action}""#);
        let command = find(&commands, &[r#""compose""#, "--project-name", "--file", &quoted]);
        assert!(!command.contains("openoxide-svc-"));
    }

    let request = app.get(format!("/services/{}/logs", service.id)).acting_as(&user);
    let (response, commands) = agent(async { request.await }).await?;
    response.assert_ok();
    find(&commands, &[r#""compose""#, "--project-name", r#""logs""#]);
    Ok(())
}

#[laravel::test]
async fn logs_of_one_container_are_read_only_from_the_services_own_stack(app: Application) -> laravel::Result<()> {
    let (user, service) = live_service(ServiceKind::Compose).await?;
    let logs = |container: &str| app.get(format!("/services/{}/logs?container={container}", service.id));

    // The fake agent answers the container listing with this one line.
    let request = logs("running%7C0%7C").acting_as(&user);
    let (response, commands) = agent(async { request.await }).await?;
    response.assert_ok();
    let project = format!("com.docker.compose.project={}", service.id);
    find(&commands, &[r#""ls""#, &project]);
    find(&commands, &[r#""container""#, r#""logs""#, r#""running|0|""#]);

    let request = logs("openoxide-traefik").acting_as(&user);
    let (response, commands) = agent(async { request.await }).await?;
    response.assert_status(404);
    assert!(!commands.iter().any(|command| command.contains("openoxide-traefik")));
    Ok(())
}

#[laravel::test]
async fn a_stack_pinned_to_pasted_yaml_ignores_its_repository(_app: Application) -> laravel::Result<()> {
    let (_, mut service) = live_service(ServiceKind::Compose).await?;
    update!(service {
        repo_url: Some("https://github.com/acme/stack"),
        source_type: Some("RAW"),
    })
    .await?;

    let Ok(DeployPlan::Compose(plan)) = plan_deploy(&service, "", 1) else {
        panic!("expected a compose plan");
    };

    assert!(matches!(plan.source, ComposeSource::Raw { .. }));
    Ok(())
}

#[laravel::test]
async fn provider_tokens_are_only_offered_to_the_providers_host(_app: Application) -> laravel::Result<()> {
    let (user, _) = live_service(ServiceKind::App).await?;
    let provider = create!(GitProvider {
        user_id: user.id,
        name: "pat",
        provider_type: "github",
        config_json: &std::collections::BTreeMap::from([("access_token".to_string(), "ghp_x".to_string())]),
        configured: true,
    })
    .await?;
    let provider = GitProvider::find_or_fail(provider.id).await?;

    assert_eq!(
        repository_auth(&provider, "git@github.com:acme/shop.git"),
        Some(RepositoryAuth::Token {
            url: "https://github.com/acme/shop.git".into(),
            token: "x-access-token:ghp_x".into(),
        })
    );
    assert_eq!(repository_auth(&provider, "https://evil.example.com/acme/shop"), None);
    assert_eq!(repository_auth(&provider, "http://github.com/acme/shop"), None);
    Ok(())
}

async fn git_provider(kind: &str, url: Option<&str>, pairs: &[(&str, &str)]) -> laravel::Result<GitProvider> {
    let user = User::factory().create().await?;
    let config: std::collections::BTreeMap<String, String> =
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let provider = create!(GitProvider {
        user_id: user.id,
        name: kind,
        provider_type: kind,
        url: url,
        config_json: &config,
        configured: true,
    })
    .await?;
    GitProvider::find_or_fail(provider.id).await
}

fn token_auth(url: &str, token: &str) -> Option<RepositoryAuth> {
    Some(RepositoryAuth::Token {
        url: url.into(),
        token: token.into(),
    })
}

#[laravel::test]
async fn every_provider_builds_clone_credentials_from_its_fields(_app: Application) -> laravel::Result<()> {
    type Case<'a> = (&'a str, Option<&'a str>, &'a [(&'a str, &'a str)], &'a str, &'a str);
    let cases: [Case; 9] = [
        (
            "github",
            Some("https://git.acme.com"),
            &[("access_token", "t")],
            "https://git.acme.com/a/b",
            "x-access-token:t",
        ),
        (
            "gitlab",
            None,
            &[("access_token", "t")],
            "https://gitlab.com/a/b",
            "oauth2:t",
        ),
        (
            "gitlab",
            Some("git.acme.com:8443/"),
            &[("access_token", "t")],
            "https://git.acme.com:8443/a/b",
            "oauth2:t",
        ),
        (
            "gitea",
            Some("http://git.lan:3000"),
            &[("access_token", "t")],
            "http://git.lan:3000/a/b",
            "oauth2:t",
        ),
        (
            "gitea",
            None,
            &[("access_token", "t")],
            "https://gitea.com/a/b",
            "oauth2:t",
        ),
        (
            "bitbucket",
            None,
            &[("api_token", "t")],
            "https://bitbucket.org/a/b",
            "x-token-auth:t",
        ),
        (
            "bitbucket",
            None,
            &[("username", "me"), ("api_token", "t")],
            "https://bitbucket.org/a/b",
            "me:t",
        ),
        (
            "bitbucket",
            None,
            &[("username", "me@acme.com"), ("api_token", "t")],
            "https://bitbucket.org/a/b",
            "x-bitbucket-api-token-auth:t",
        ),
        (
            "bitbucket",
            None,
            &[("username", "me"), ("app_password", "t")],
            "https://bitbucket.org/a/b",
            "me:t",
        ),
    ];

    for (kind, url, pairs, repo, token) in cases {
        let provider = git_provider(kind, url, pairs).await?;
        let auth = repository_auth(&provider, repo);
        assert_eq!(auth, token_auth(repo, token), "{kind} {pairs:?}");
        assert_eq!(
            auth.unwrap().secrets(),
            ["t".to_string(), STANDARD.encode(token)],
            "{kind}"
        );
        assert_eq!(repository_auth(&provider, "https://evil.example.com/a/b"), None);
    }

    Ok(())
}

#[laravel::test]
async fn incomplete_or_unsafe_credentials_leave_the_clone_anonymous(_app: Application) -> laravel::Result<()> {
    for (kind, url, pairs, repo) in [
        ("github", None, &[][..], "https://github.com/a/b"),
        (
            "gitlab",
            None,
            &[("client_id", "i"), ("client_secret", "s")],
            "https://gitlab.com/a/b",
        ),
        (
            "gitea",
            Some("https://git.lan"),
            &[("access_token", "t")],
            "http://git.lan/a/b",
        ),
        ("bitbucket", None, &[("app_password", "t")], "https://bitbucket.org/a/b"),
        (
            "bitbucket",
            None,
            &[("username", "me@acme.com"), ("app_password", "t")],
            "https://bitbucket.org/a/b",
        ),
    ] {
        let provider = git_provider(kind, url, pairs).await?;
        assert_eq!(repository_auth(&provider, repo), None, "{kind}");
    }

    Ok(())
}

#[laravel::test]
async fn a_github_enterprise_app_clones_with_an_installation_token(_app: Application) -> laravel::Result<()> {
    let key = include_str!("support/github_app_test_key.pem");
    let provider = git_provider(
        "github",
        Some("https://git.acme.com"),
        &[("app_id", "7"), ("private_key", key)],
    )
    .await?;
    let http = client::fake()
        .with("git.acme.com/api/v3/repos/a/b/installation", json!({ "id": 42 }))
        .with(
            "git.acme.com/api/v3/app/installations/42/access_tokens",
            json!({ "token": "ghs" }),
        );

    let auth = app_auth(&provider, "git@git.acme.com:a/b.git").await.unwrap();
    assert_eq!(auth, token_auth("https://git.acme.com/a/b.git", "x-access-token:ghs"));
    assert_eq!(app_auth(&provider, "https://github.com/a/b").await, Ok(None));
    http.assert_sent_count(2);

    Ok(())
}

async fn synced(service: &Service) -> laravel::Result<(Vec<String>, Vec<String>)> {
    synced_answering(service, |payload| {
        if payload.contains(r#""ps""#) && payload.contains("json") {
            r#"{"Name":"1-web-1","Service":"web"}"#
        } else {
            "running|0|"
        }
    })
    .await
}

async fn synced_answering(
    service: &Service,
    respond: fn(&str) -> &'static str,
) -> laravel::Result<(Vec<String>, Vec<String>)> {
    let server = Server::find_or_fail(service.server_id.unwrap()).await?;
    let executor = app::services::server_executor::ServerExecutor::new(&server).unwrap();
    let (notes, commands) = agent_answering(routing::sync(service, &executor), respond).await?;
    Ok((notes.unwrap(), commands))
}

#[laravel::test]
async fn a_standalone_service_joins_the_legacy_proxy_network(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    domain(&service, None).await?;

    let (_, commands) = synced(&service).await?;

    find(&commands, &[r#""connect""#, r#""openoxide""#, "openoxide-svc-"]);
    assert!(
        !commands.iter().any(|command| command.contains("openoxide-swarm")),
        "{commands:#?}"
    );
    find(&commands, &["tee", "openoxide-svc-", "http://openoxide-svc-"]);
    Ok(())
}

#[laravel::test]
async fn a_swarm_service_is_reached_by_its_alias_without_connecting_a_container(
    _app: Application,
) -> laravel::Result<()> {
    let (_, mut service) = live_service(ServiceKind::App).await?;
    update!(service {
        deploy_mode: app::models::DeployMode::Swarm
    })
    .await?;
    domain(&service, None).await?;

    let (_, commands) = synced(&service).await?;

    let alias = format!("http://openoxide-svc-{}:8080", service.id);
    find(&commands, &["tee", "traefik/dynamic/openoxide-svc-", &alias]);
    // The task has no container name to connect; only a container Traefik is attached to the overlay.
    find(
        &commands,
        &[r#""connect""#, r#""openoxide-swarm""#, r#""openoxide-traefik""#],
    );
    assert!(
        !commands
            .iter()
            .any(|command| command.contains(r#""connect""#)
                && command.contains(&format!("openoxide-svc-{}", service.id))),
        "{commands:#?}"
    );
    Ok(())
}

#[laravel::test]
async fn a_swarm_service_proxy_needs_no_attachment_and_hosts_standalone_containers_on_the_overlay(
    _app: Application,
) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let mut server = Server::find_or_fail(service.server_id.unwrap()).await?;
    update!(server {
        proxy_mode: "swarm_service",
        swarm_role: Some("manager"),
    })
    .await?;
    domain(&service, None).await?;

    // The proxy is a Swarm service here, so its state is read from `service inspect` and `service ps`.
    let (_, commands) = synced_answering(&service, |payload| {
        if payload.contains(r#""service""#) && payload.contains(r#""inspect""#) {
            r#"[{"ID":"x","Spec":{"Name":"openoxide-traefik_traefik","TaskTemplate":{"ContainerSpec":{"Image":"traefik:v3"}}}}]"#
        } else if payload.contains(r#""service""#) && payload.contains(r#""ps""#) {
            r#"{"ID":"t","CurrentState":"Running 5 seconds ago","DesiredState":"Running"}"#
        } else {
            "running|0|"
        }
    })
    .await?;

    // A Swarm service cannot join the bridge, so the standalone container goes on the overlay.
    find(&commands, &[r#""connect""#, r#""openoxide-swarm""#, "openoxide-svc-"]);
    assert!(
        !commands
            .iter()
            .any(|command| command.contains(r#""openoxide-traefik""#) && command.contains(r#""connect""#))
    );
    Ok(())
}

#[laravel::test]
async fn proxy_notes_warn_about_https_and_acme_settings(_app: Application) -> laravel::Result<()> {
    let (_, service) = live_service(ServiceKind::App).await?;
    let domain = domain(&service, None).await?;
    let mut server = Server::find_or_fail(service.server_id.unwrap()).await?;
    update!(server {
        proxy_https_enabled: false,
    })
    .await?;

    let notes = routing::proxy_notes(&server, &[domain]);
    assert!(notes.iter().any(|note| note.contains("HTTPS is disabled")));
    assert!(notes.iter().any(|note| note.contains("ACME email")));
    Ok(())
}
