//! A real GitLab CE in Docker: probe, private listing and clone, and a push webhook.
//! Slow and needs about 4 GB of memory: `cargo test --test gitlab_e2e -- --ignored`.

use std::collections::BTreeMap;
use std::time::Duration;

use app::jobs::DeployService;
use app::models::{GitProvider, Project, Server, Service, ServiceKind, User};
use app::services::deploy::{RepositoryAuth, repository_auth};
use app::services::git::probe_provider;
use axum::body::Bytes;
use axum::http::HeaderMap;
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use os::git::GitCli;
use os::git::types::GitAuth;
use testcontainers::core::{ExecCommand, Host, IntoContainerPort};
use testcontainers::runners::AsyncRunner;
use testcontainers::{GenericImage, ImageExt};
use tokio::sync::mpsc;

const SECRET: &str = "e2e-hook-secret";
const TOKEN: &str = "glpat-e2e0123456789abcdef";

#[laravel::test]
#[ignore = "boots gitlab/gitlab-ce, which takes several minutes"]
async fn a_real_gitlab_serves_private_projects_and_delivers_pushes(app: Application) -> laravel::Result<()> {
    let gitlab = GenericImage::new("gitlab/gitlab-ce", "latest")
        .with_exposed_port(80.tcp())
        .with_env_var("GITLAB_ROOT_PASSWORD", "e2e-Zq7!vK2#pLm9")
        .with_env_var(
            "GITLAB_OMNIBUS_CONFIG",
            "external_url 'http://localhost'; prometheus_monitoring['enable'] = false",
        )
        .with_host("host.docker.internal", Host::HostGateway)
        .with_shm_size(256 * 1024 * 1024)
        .with_startup_timeout(Duration::from_secs(600))
        .start()
        .await
        .expect("gitlab container should start");
    let port = gitlab.get_host_port_ipv4(80).await.expect("gitlab port");
    let base = format!("http://127.0.0.1:{port}");
    // The sign-in page answers only once Rails and its database are ready.
    for attempt in 0.. {
        match client::get(format!("{base}/users/sign_in")).await {
            Ok(response) if response.successful() => break,
            _ if attempt < 300 => tokio::time::sleep(Duration::from_secs(3)).await,
            _ => panic!("gitlab never became ready"),
        }
    }

    let script = format!(
        "t = User.find_by_username('root').personal_access_tokens.new(\
             name: 'e2e', scopes: ['api', 'read_repository'], expires_at: 7.days.from_now); \
         t.set_token('{TOKEN}'); t.save!; \
         ApplicationSetting.current.update!(allow_local_requests_from_web_hooks_and_services: true)"
    );
    let mut seeded = gitlab
        .exec(ExecCommand::new(["gitlab-rails", "runner", script.as_str()]))
        .await
        .expect("seed gitlab");
    let errors = seeded.stderr_to_vec().await.expect("exec output");
    assert_eq!(
        seeded.exit_code().await.expect("exit code"),
        Some(0),
        "{}",
        String::from_utf8_lossy(&errors)
    );

    let authorization = format!("Bearer {TOKEN}");
    let made = client::post(format!("{base}/api/v4/projects"))
        .header("Authorization", authorization.as_str())
        .json(json!({ "name": "vault", "visibility": "private", "initialize_with_readme": true }))
        .await?;
    assert!(made.successful(), "{}", made.text());

    let config = BTreeMap::from([
        ("access_token".to_string(), TOKEN.to_string()),
        ("secret".to_string(), SECRET.to_string()),
    ]);
    probe_provider("gitlab", Some(&base), &config).await.unwrap();
    let bad = BTreeMap::from([("access_token".to_string(), "glpat-wrong".to_string())]);
    let rejected = probe_provider("gitlab", Some(&base), &bad).await.unwrap_err();
    assert!(rejected.contains("HTTP 401"), "{rejected}");

    let user = User::factory().create().await?;
    let created = create!(GitProvider {
        user_id: user.id,
        name: "gitlab",
        provider_type: "gitlab",
        url: Some(base.as_str()),
        config_json: &config,
        configured: true,
    })
    .await?;
    let provider = GitProvider::find_or_fail(created.id).await?;
    app.get(format!("/git-providers/{}/repos", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("root/vault")
        .assert_see(r#""private":true"#);
    app.get(format!("/git-providers/{}/branches?repo=root/vault", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("main");

    let Some(RepositoryAuth::Token { url, token }) = repository_auth(&provider, &format!("{base}/root/vault.git"))
    else {
        panic!("the provider should offer a token");
    };
    let checkout = tempfile::tempdir().unwrap();
    let destination = checkout.path().join("vault");
    GitCli::new_local()
        .clone(url)
        .auth(GitAuth::Token(token))
        .destination(destination.to_string_lossy())
        .run()
        .await
        .expect("private clone");
    assert!(destination.join("README.md").exists());

    let (captured, mut deliveries) = mpsc::channel::<(HeaderMap, Bytes)>(4);
    let listener = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let hook_port = listener.local_addr().unwrap().port();
    let receiver = axum::Router::new().fallback(move |headers: HeaderMap, body: Bytes| {
        let captured = captured.clone();
        async move {
            let _ = captured.send((headers, body)).await;
        }
    });
    tokio::spawn(async move { axum::serve(listener, receiver).await });

    let made = client::post(format!("{base}/api/v4/projects/root%2Fvault/hooks"))
        .header("Authorization", authorization.as_str())
        .json(json!({
            "url": format!("http://host.docker.internal:{hook_port}/webhooks/gitlab"),
            "push_events": true,
            "token": SECRET,
        }))
        .await?;

    assert!(made.successful(), "{}", made.text());
    let made = client::post(format!(
        "{base}/api/v4/projects/root%2Fvault/repository/files/change.txt"
    ))
    .header("Authorization", authorization.as_str())
    .json(json!({ "branch": "main", "content": "hello", "commit_message": "change" }))
    .await?;
    assert!(made.successful(), "{}", made.text());
    let (headers, body) = tokio::time::timeout(Duration::from_secs(120), deliveries.recv())
        .await
        .expect("gitlab should deliver the push")
        .unwrap();

    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.1",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "e2e",
        slug: "e2e",
        description: None::<String>,
    })
    .await?;
    let mut service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        kind: ServiceKind::App,
        repo_url: Some("http://localhost/root/vault.git"),
        branch: "main",
        port: 3000,
    })
    .await?;
    update!(service { auto_deploy: true }).await?;

    let queue = laravel::queue::fake();
    let mut request = app.post("/webhooks/gitlab");
    for name in [
        "content-type",
        "x-gitlab-event",
        "x-gitlab-event-uuid",
        "x-gitlab-token",
    ] {
        request = request.header(name, headers[name].to_str().unwrap());
    }
    request
        .body(String::from_utf8(body.to_vec()).unwrap())
        .await
        .assert_status(202);
    queue.assert_pushed_times::<DeployService>(1);

    Ok(())
}
