use app::models::{AuditLog, Project, Registry, Server, Service, ServiceKind, User};
use app::services::deploy::RegistryLogin;
use app::services::registry::probe_registry;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;
use wiremock::matchers::{basic_auth, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[laravel::test]
async fn user_can_manage_registries(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Registry Tester",
        email: "registry@example.com",
        password: "password123",
    })
    .await?;

    let index_res = app.get("/registries").acting_as(&user).await;
    index_res.assert_ok();

    let store_res = app
        .post("/registries")
        .acting_as(&user)
        .form([
            ("name", "Production GHCR"),
            ("registry_url", "ghcr.io/openoxide"),
            ("username", "octocat"),
            ("password", "ghp_secret_token"),
        ])
        .await;
    store_res.assert_redirect_to("/registries");

    let registry = Registry::query()
        .filter(Registry::user_id.eq(user.id))
        .first()
        .await?
        .expect("registry should exist");

    assert_eq!(registry.name, "Production GHCR");
    assert_eq!(registry.registry_url, "ghcr.io/openoxide");
    assert_eq!(registry.password.to_string(), "ghp_secret_token");

    let update_res = app
        .patch(format!("/registries/{}", registry.id))
        .acting_as(&user)
        .form([
            ("name", "Docker Hub"),
            ("registry_url", "docker.io/openoxide"),
            ("username", "dockeruser"),
            ("password", ""),
        ])
        .await;
    update_res.assert_redirect_to("/registries");

    let updated = Registry::find(registry.id).await?.unwrap();
    assert_eq!(updated.name, "Docker Hub");
    assert_eq!(updated.registry_url, "docker.io/openoxide");
    assert_eq!(updated.password.to_string(), "ghp_secret_token");

    let delete_res = app
        .delete(format!("/registries/{}", registry.id))
        .acting_as(&user)
        .await;
    delete_res.assert_redirect_to("/registries");

    assert!(Registry::find(registry.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn registries_reject_another_users_server(app: Application) -> laravel::Result<()> {
    let owner = create!(User {
        name: "Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await?;
    let other = create!(User {
        name: "Other",
        email: "other@example.com",
        password: "password123",
    })
    .await?;
    let foreign = create!(Server {
        user_id: other.id,
        name: "Foreign",
        host: "203.0.113.10",
        port: 22,
        username: "root",
    })
    .await?;
    let registry = create!(Registry {
        user_id: owner.id,
        name: "Mine",
        registry_url: "ghcr.io/mine",
        username: "octocat",
        password: "secret",
    })
    .await?;
    let data = json!({
        "name": "Stolen",
        "registry_url": "ghcr.io/mine",
        "username": "octocat",
        "password": "secret",
        "server_id": foreign.id,
    });

    app.post("/registries")
        .acting_as(&owner)
        .json(data.clone())
        .await
        .assert_unprocessable()
        .assert_invalid(&["server_id"]);
    app.patch(format!("/registries/{}", registry.id))
        .acting_as(&owner)
        .json(data)
        .await
        .assert_unprocessable()
        .assert_invalid(&["server_id"]);

    app.assert_database_count("registries", 1).await;
    assert_eq!(Registry::find_or_fail(registry.id).await?.server_id, None);

    Ok(())
}

#[laravel::test]
async fn patching_a_registry_keeps_the_fields_left_out(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Partial",
        email: "partial-registry@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "edge",
        host: "10.0.0.9",
    })
    .await?;
    let registry = create!(Registry {
        user_id: user.id,
        server_id: Some(server.id),
        name: "ghcr",
        registry_url: "ghcr.io",
        username: "octocat",
        password: "secret",
    })
    .await?;

    app.patch(format!("/registries/{}", registry.id))
        .acting_as(&user)
        .json(json!({ "name": "renamed" }))
        .await
        .assert_redirect_to("/registries");

    let updated = Registry::find_or_fail(registry.id).await?;
    assert_eq!(updated.name, "renamed");
    assert_eq!(updated.server_id, Some(server.id));
    assert_eq!(updated.registry_url, "ghcr.io");
    assert_eq!(updated.username, "octocat");
    assert_eq!(updated.password.to_string(), "secret");

    Ok(())
}

#[laravel::test]
async fn a_registry_in_use_is_kept_and_changes_are_audited(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/registries")
        .acting_as(&user)
        .form([
            ("name", "private"),
            ("registry_url", "registry.example.com"),
            ("username", "u"),
            ("password", "p"),
        ])
        .await
        .assert_redirect_to("/registries");
    let registry = Registry::query()
        .filter(Registry::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert!(
        AuditLog::query()
            .filter(AuditLog::user_id.eq(user.id) & AuditLog::action.eq("registry.created"))
            .exists()
            .await?
    );
    let project = create!(Project {
        user_id: user.id,
        name: "p",
        slug: "p",
    })
    .await?;
    create!(Service {
        project_id: project.id,
        name: "web",
        kind: ServiceKind::App,
        registry_id: Some(registry.id),
    })
    .await?;

    app.delete(format!("/registries/{}", registry.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/registries");
    assert!(Registry::find(registry.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn a_registry_test_fails_when_the_credentials_are_rejected(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    Mock::given(path("/v2/"))
        .respond_with(ResponseTemplate::new(401).insert_header("www-authenticate", "Basic realm=\"r\""))
        .mount(&server)
        .await;

    assert!(probe_registry(&server.uri(), "u", "wrong").await.is_err());

    Ok(())
}

#[laravel::test]
async fn bare_image_names_are_pulled_from_the_registry_prefix(_app: Application) -> laravel::Result<()> {
    let login = RegistryLogin::new("https://ghcr.io/acme/", "u", "p");

    assert_eq!(login.host, "ghcr.io");
    assert_eq!(login.qualify("web:1"), "ghcr.io/acme/web:1");
    assert_eq!(login.qualify("ghcr.io/other/web:1"), "ghcr.io/other/web:1");

    Ok(())
}

#[laravel::test]
async fn the_edit_form_tests_with_the_stored_password_when_left_blank(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let server = MockServer::start().await;
    Mock::given(path("/v2/"))
        .and(basic_auth("octocat", "stored-token"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let registry = create!(Registry {
        user_id: user.id,
        name: "mine",
        registry_url: server.uri(),
        username: "octocat",
        password: "stored-token",
    })
    .await?;
    let data = json!({
        "id": registry.id,
        "registry_url": server.uri(),
        "username": "octocat",
        "password": "",
    });

    app.post("/registries/test")
        .acting_as(&other)
        .json(data.clone())
        .await
        .assert_not_found();
    app.post("/registries/test")
        .acting_as(&user)
        .json(data)
        .await
        .assert_ok()
        .assert_json_path("ok", true);
    app.post("/registries/test")
        .acting_as(&user)
        .json(json!({ "registry_url": server.uri(), "username": "octocat" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["password"]);

    Ok(())
}

#[laravel::test]
async fn a_registry_with_a_server_is_tested_from_that_server(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let panel = MockServer::start().await;
    // Nothing may be checked from the panel when the registry names a server.
    Mock::given(path("/v2/"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&panel)
        .await;
    let edge = create!(Server {
        user_id: user.id,
        name: "edge-without-key",
        host: "edge.example.com",
    })
    .await?;
    let registry = create!(Registry {
        user_id: user.id,
        server_id: Some(edge.id),
        name: "mine",
        registry_url: panel.uri(),
        username: "octocat",
        password: "secret",
    })
    .await?;

    let saved = app
        .post(format!("/registries/{}/test", registry.id))
        .acting_as(&user)
        .await;
    saved
        .assert_ok()
        .assert_json_path("ok", false)
        .assert_see("edge-without-key");
    assert_eq!(
        Registry::find_or_fail(registry.id).await?.last_test_status.as_deref(),
        Some("failed")
    );

    let form = json!({
        "registry_url": panel.uri(),
        "username": "octocat",
        "password": "secret",
        "server_id": edge.id,
    });
    app.post("/registries/test")
        .acting_as(&user)
        .json(form.clone())
        .await
        .assert_ok()
        .assert_json_path("ok", false)
        .assert_see("edge-without-key");
    app.post("/registries/test")
        .acting_as(&other)
        .json(form)
        .await
        .assert_unprocessable()
        .assert_invalid(&["server_id"]);

    Ok(())
}
