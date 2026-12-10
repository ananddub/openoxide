use app::models::{Project, Server, Service, User};
use app::services::public_ip::{detect, public_ipv4, resolve_panel_ip, server_public_ip};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[test]
fn only_public_ipv4_literals_are_accepted() {
    assert_eq!(public_ipv4("8.8.8.8").unwrap().to_string(), "8.8.8.8");
    assert_eq!(public_ipv4(" 16.178.136.229 ").unwrap().to_string(), "16.178.136.229");

    for rejected in [
        "127.0.0.1",
        "0.0.0.0",
        "10.1.2.3",
        "172.16.0.1",
        "172.31.46.191",
        "192.168.1.5",
        "169.254.1.1",
        "255.255.255.255",
        "host.docker.internal",
        "example.com",
        "300.1.1.1",
        "",
    ] {
        assert!(public_ipv4(rejected).is_none(), "{rejected}");
    }
    assert!(public_ipv4("172.32.0.1").is_some());
}

#[test]
fn panel_ip_prefers_the_explicit_address_then_the_first_public_url() {
    let urls = [
        Some("https://panel.example.com"),
        Some("http://16.178.136.229:18000/app"),
    ];
    assert_eq!(resolve_panel_ip(Some("8.8.4.4"), &urls).unwrap().to_string(), "8.8.4.4");
    assert_eq!(resolve_panel_ip(None, &urls).unwrap().to_string(), "16.178.136.229");
    assert_eq!(
        resolve_panel_ip(Some("10.0.0.1"), &[Some("http://user@1.2.3.4:80")])
            .unwrap()
            .to_string(),
        "1.2.3.4"
    );
    assert!(resolve_panel_ip(None, &[Some("http://localhost:8000"), Some("http://192.168.1.2")]).is_none());
    assert!(resolve_panel_ip(Some("127.0.0.1"), &[None]).is_none());
}

async fn service_on(host: &str, is_local: Option<bool>) -> laravel::Result<(User, Service)> {
    let user = create!(User {
        name: "Owner",
        email: "validate@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "core",
        slug: "core",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        is_local: is_local,
        name: "node",
        host: host,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
    })
    .await?;
    Ok((user, service))
}

#[laravel::test]
async fn domain_validation_matches_the_resolved_ip_against_the_server(app: Application) -> laravel::Result<()> {
    let (user, service) = service_on("8.8.8.8", None).await?;
    let url = format!("/services/{}/domains/validate", service.id);

    let matched = app.post(&url).acting_as(&user).json(json!({ "host": "8.8.8.8" })).await;
    matched.assert_ok();
    let body = matched.json();
    assert_eq!(body["valid"], true);
    assert_eq!(body["expected_ip"], "8.8.8.8");
    assert_eq!(body["resolved_ips"], json!(["8.8.8.8"]));

    let mismatched = app.post(&url).acting_as(&user).json(json!({ "host": "1.1.1.1" })).await;
    mismatched.assert_ok();
    let body = mismatched.json();
    assert_eq!(body["valid"], false);
    assert_eq!(body["resolved_ips"], json!(["1.1.1.1"]));
    assert!(body["message"].as_str().unwrap().contains("8.8.8.8"));
    Ok(())
}

#[laravel::test]
async fn domain_validation_reports_an_unknown_expected_ip_for_a_private_server(
    app: Application,
) -> laravel::Result<()> {
    let (user, service) = service_on("host.docker.internal", Some(true)).await?;

    let response = app
        .post(format!("/services/{}/domains/validate", service.id))
        .acting_as(&user)
        .json(json!({ "host": "1.1.1.1" }))
        .await;
    response.assert_ok();
    let body = response.json();
    assert_eq!(body["valid"], false);
    assert!(body["expected_ip"].is_null());
    assert!(body["message"].as_str().unwrap().contains("unknown"));
    Ok(())
}

#[laravel::test]
async fn domain_validation_requires_a_host_and_the_owner(app: Application) -> laravel::Result<()> {
    let (user, service) = service_on("8.8.8.8", None).await?;
    let url = format!("/services/{}/domains/validate", service.id);

    app.post(&url)
        .acting_as(&user)
        .json(json!({ "host": "" }))
        .await
        .assert_status(laravel::http::StatusCode::UNPROCESSABLE_ENTITY);

    let stranger = create!(User {
        name: "Stranger",
        email: "stranger@example.com",
        password: "password123",
    })
    .await?;
    let denied = app
        .post(&url)
        .acting_as(&stranger)
        .json(json!({ "host": "8.8.8.8" }))
        .await;
    assert!(!denied.status().is_success());
    Ok(())
}

#[laravel::test]
async fn domain_validation_prefers_the_stored_server_public_ip(app: Application) -> laravel::Result<()> {
    let (user, service) = service_on("host.docker.internal", Some(true)).await?;
    let mut server = Server::find_or_fail(service.server_id.unwrap()).await?;
    laravel::model::update!(server {
        public_ip: Some("16.178.136.229"),
    })
    .await?;
    assert_eq!(server_public_ip(&server).unwrap().to_string(), "16.178.136.229");

    let response = app
        .post(format!("/services/{}/domains/validate", service.id))
        .acting_as(&user)
        .json(json!({ "host": "16.178.136.229" }))
        .await;
    response.assert_ok();
    let body = response.json();
    assert_eq!(body["valid"], true);
    assert_eq!(body["expected_ip"], "16.178.136.229");
    Ok(())
}

#[laravel::test]
async fn a_public_ipv4_host_is_its_own_detected_ip(_app: Application) -> laravel::Result<()> {
    assert_eq!(detect("8.8.4.4", false).await.unwrap().to_string(), "8.8.4.4");
    assert_eq!(detect("8.8.4.4", true).await.unwrap().to_string(), "8.8.4.4");
    Ok(())
}
