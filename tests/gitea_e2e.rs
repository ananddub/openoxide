//! A real Gitea in Docker: token probe, paged private listing, private clone and
//! JSON and form webhook deliveries.
//! Skipped, with a message, where Docker is not available.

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
use testcontainers::core::{ExecCommand, Host, IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::sync::mpsc;

const SECRET: &str = "e2e-hook-secret";

async fn admin(gitea: &ContainerAsync<GenericImage>, args: &[&str]) -> String {
    let command: Vec<&str> = ["su-exec", "git", "gitea", "admin", "user"]
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    let mut result = gitea.exec(ExecCommand::new(command)).await.expect("exec in gitea");
    String::from_utf8(result.stdout_to_vec().await.expect("exec output")).unwrap()
}

#[laravel::test]
async fn a_real_gitea_serves_private_repositories_and_delivers_signed_pushes(app: Application) -> laravel::Result<()> {
    // Only a missing Docker skips; a Gitea that fails to start is a failure.
    if testcontainers::core::client::docker_client_instance().await.is_err() {
        eprintln!("skipping the Gitea end-to-end test: Docker is not available");
        return Ok(());
    }
    let gitea = GenericImage::new("gitea/gitea", "1.22")
        .with_exposed_port(3000.tcp())
        .with_wait_for(WaitFor::message_on_stdout("Starting new Web server"))
        .with_env_var("GITEA__security__INSTALL_LOCK", "true")
        .with_env_var("GITEA__webhook__ALLOWED_HOST_LIST", "*")
        // Smaller than the page size the panel asks for, so listings must follow the next page.
        .with_env_var("GITEA__api__MAX_RESPONSE_ITEMS", "2")
        .with_host("host.docker.internal", Host::HostGateway)
        .start()
        .await
        .expect("gitea container should start");
    let port = gitea.get_host_port_ipv4(3000).await.expect("gitea port");
    let base = format!("http://127.0.0.1:{port}");
    for attempt in 0.. {
        match client::get(format!("{base}/api/healthz")).await {
            Ok(response) if response.successful() => break,
            _ if attempt < 120 => tokio::time::sleep(Duration::from_millis(500)).await,
            _ => panic!("gitea never became healthy"),
        }
    }

    admin(
        &gitea,
        &[
            "create",
            "--username",
            "tester",
            "--password",
            "e2e-Passw0rd!",
            "--email",
            "tester@example.com",
            "--admin",
            "--must-change-password=false",
        ],
    )
    .await;
    let generate = async |name: &str, scopes: &str| {
        let args = [
            "generate-access-token",
            "--username",
            "tester",
            "--token-name",
            name,
            "--scopes",
            scopes,
            "--raw",
        ];
        admin(&gitea, &args).await.trim().to_string()
    };
    // The panel gets only the scopes the form asks for; `setup` populates the server.
    let setup = generate("setup", "all").await;
    let token = generate("panel", "read:user,read:repository").await;
    let authorization = format!("token {setup}");
    let created = client::post(format!("{base}/api/v1/user/repos"))
        .header("Authorization", authorization.as_str())
        .json(json!({ "name": "vault", "private": true, "auto_init": true, "default_branch": "main" }))
        .await?;
    assert_eq!(created.status().as_u16(), 201, "{}", created.text());
    for name in ["ledger", "notes"] {
        let made = client::post(format!("{base}/api/v1/user/repos"))
            .header("Authorization", authorization.as_str())
            .json(json!({ "name": name, "private": true }))
            .await?;
        assert!(made.successful(), "{}", made.text());
    }
    for branch in ["release/1.0", "staging"] {
        let made = client::post(format!("{base}/api/v1/repos/tester/vault/branches"))
            .header("Authorization", authorization.as_str())
            .json(json!({ "new_branch_name": branch }))
            .await?;
        assert!(made.successful(), "{}", made.text());
    }

    let config = BTreeMap::from([
        ("access_token".to_string(), token.clone()),
        ("secret".to_string(), SECRET.to_string()),
    ]);
    probe_provider("gitea", Some(&base), &config).await.unwrap();
    let bad = BTreeMap::from([("access_token".to_string(), "0".repeat(40))]);
    let rejected = probe_provider("gitea", Some(&base), &bad).await.unwrap_err();
    assert!(rejected.contains("HTTP 401"), "{rejected}");

    let user = User::factory().create().await?;
    let created = create!(GitProvider {
        user_id: user.id,
        name: "gitea",
        provider_type: "gitea",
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
        .assert_see("tester/vault")
        .assert_see("tester/ledger")
        .assert_see("tester/notes")
        .assert_see(r#""private":true"#);
    app.get(format!("/git-providers/{}/branches?repo=tester/vault", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("main")
        .assert_see("staging")
        .assert_see("release");

    let repo_url = format!("{base}/tester/vault.git");
    let Some(RepositoryAuth::Token { url, token: basic }) = repository_auth(&provider, &repo_url) else {
        panic!("the provider should offer a token");
    };
    let checkout = tempfile::tempdir().unwrap();
    let anonymous = GitCli::new_local()
        .clone(url.clone())
        .destination(checkout.path().join("anonymous").to_string_lossy())
        .run()
        .await;
    assert!(anonymous.is_err(), "the repository should be private");
    let destination = checkout.path().join("vault");
    GitCli::new_local()
        .clone(url)
        .auth(GitAuth::Token(basic))
        .destination(destination.to_string_lossy())
        .run()
        .await
        .expect("private clone");
    assert!(destination.join("README.md").exists());

    // Gitea posts to this listener; the captured request is then handed to the app untouched.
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

    for content_type in ["json", "form"] {
        let hook = client::post(format!("{base}/api/v1/repos/tester/vault/hooks"))
            .header("Authorization", authorization.as_str())
            .json(json!({
                "type": "gitea",
                "active": true,
                "events": ["push"],
                "branch_filter": "main",
                "config": {
                    "url": format!("http://host.docker.internal:{hook_port}/webhooks/gitea"),
                    "content_type": content_type,
                    "secret": SECRET,
                },
            }))
            .await?;
        assert_eq!(hook.status().as_u16(), 201, "{}", hook.text());
    }
    let pushed = client::post(format!("{base}/api/v1/repos/tester/vault/contents/change.txt"))
        .header("Authorization", authorization.as_str())
        .json(json!({ "content": "aGVsbG8=", "message": "change", "branch": "main" }))
        .await?;
    assert_eq!(pushed.status().as_u16(), 201, "{}", pushed.text());

    let mut received = Vec::new();
    for _ in 0..2 {
        let delivery = tokio::time::timeout(Duration::from_secs(60), deliveries.recv())
            .await
            .expect("gitea should deliver the push")
            .unwrap();
        received.push(delivery);
    }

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
        repo_url: Some("http://localhost:3000/tester/vault.git"),
        branch: "main",
        port: 3000,
    })
    .await?;
    update!(service { auto_deploy: true }).await?;

    let queue = laravel::queue::fake();
    for (headers, body) in &received {
        let mut request = app.post("/webhooks/gitea");
        for name in ["content-type", "x-gitea-event", "x-gitea-delivery", "x-gitea-signature"] {
            request = request.header(name, headers[name].to_str().unwrap());
        }
        request
            .body(String::from_utf8(body.to_vec()).unwrap())
            .await
            .assert_status(202);
    }
    assert!(received.iter().any(|(_, body)| body.starts_with(b"payload=")));
    // The second delivery is either deduplicated or finds the first still queued.
    queue.assert_pushed_times::<DeployService>(1);

    Ok(())
}
