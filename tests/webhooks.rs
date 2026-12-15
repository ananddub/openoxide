use app::jobs::DeployService;
use app::models::{Deployment, GitProvider, Project, Server, Service, ServiceKind, User};
use hmac::{Hmac, Mac};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use sha2::Sha256;

const SECRET: &str = "hook-secret";

fn sign(secret: &str, body: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    let hex: String = mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256={hex}")
}

fn push(branch: &str) -> String {
    serde_json::json!({
        "ref": format!("refs/heads/{branch}"),
        "after": "abc123",
        "repository": { "html_url": "https://github.com/Acme/Shop" },
    })
    .to_string()
}

async fn tracked_service(auto_deploy: bool) -> laravel::Result<Service> {
    let user = create!(User {
        name: "Hooker",
        email: "hooks@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.1",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "hooks",
        slug: "hooks",
        description: None::<String>,
    })
    .await?;
    create!(GitProvider {
        user_id: user.id,
        name: "app",
        provider_type: "github",
        config_json: &std::collections::BTreeMap::from([("secret".to_string(), SECRET.to_string())]),
        configured: true,
    })
    .await?;
    let mut service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        kind: ServiceKind::App,
        repo_url: Some("git@github.com:acme/shop.git"),
        branch: "main",
        port: 3000,
    })
    .await?;
    update!(service {
        auto_deploy: auto_deploy
    })
    .await?;
    Ok(service)
}

async fn deliver(app: &Application, path: &str, event: &str, body: &str, signature: &str) -> TestResponse {
    app.post(path)
        .header("content-type", "application/json")
        .header("x-github-event", event)
        .header("x-github-delivery", "delivery-1")
        .header("x-hub-signature-256", signature)
        .body(body.to_string())
        .await
}

#[laravel::test]
async fn a_signed_push_queues_one_deployment_per_delivery(app: Application) -> laravel::Result<()> {
    let service = tracked_service(true).await?;
    let queue = laravel::queue::fake();
    let body = push("main");

    for path in ["/api/webhooks/github", "/webhooks/github"] {
        deliver(&app, path, "push", &body, &sign(SECRET, &body))
            .await
            .assert_status(202);
    }

    queue.assert_pushed_times::<DeployService>(1);
    let deployment = Deployment::query()
        .filter(Deployment::service_id.eq(service.id))
        .first()
        .await?
        .unwrap();
    assert_eq!(deployment.commit_sha.as_deref(), Some("abc123"));
    Ok(())
}

#[laravel::test]
async fn a_wrong_signature_is_refused(app: Application) -> laravel::Result<()> {
    tracked_service(true).await?;
    let queue = laravel::queue::fake();
    let body = push("main");

    deliver(&app, "/api/webhooks/github", "push", &body, &sign("guess", &body))
        .await
        .assert_status(401);

    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn other_branches_and_pings_are_acknowledged_without_deploying(app: Application) -> laravel::Result<()> {
    tracked_service(true).await?;
    let queue = laravel::queue::fake();

    for (event, body) in [("push", push("develop")), ("ping", "{}".to_string())] {
        deliver(&app, "/api/webhooks/github", event, &body, &sign(SECRET, &body))
            .await
            .assert_status(202);
    }

    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn services_with_auto_deploy_off_are_left_alone(app: Application) -> laravel::Result<()> {
    tracked_service(false).await?;
    let queue = laravel::queue::fake();
    let body = push("main");

    deliver(&app, "/api/webhooks/github", "push", &body, &sign(SECRET, &body))
        .await
        .assert_status(202);

    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn pull_request_events_are_acknowledged_without_deploying(app: Application) -> laravel::Result<()> {
    tracked_service(true).await?;
    let queue = laravel::queue::fake();
    let body = r#"{"action":"opened","number":1}"#;

    deliver(&app, "/api/webhooks/github", "pull_request", body, &sign(SECRET, body))
        .await
        .assert_status(202);

    queue.assert_nothing_pushed();
    Ok(())
}
