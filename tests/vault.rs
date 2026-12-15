use app::models::{Environment, Project, User, VaultProvider};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn user_can_manage_vault_providers(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Vault Tester",
        email: "vault@example.com",
        password: "password123",
    })
    .await?;

    let index_res = app.get("/vault-providers").acting_as(&user).await;
    index_res.assert_ok();

    let store_res = app
        .post("/vault-providers")
        .acting_as(&user)
        .form([
            ("name", "prod-vault"),
            ("provider_type", "HASHICORP"),
            ("api_url", "https://vault.example.com:8200"),
            ("auth_token", "hvs.secret-token"),
            ("namespace", "admin"),
            ("config_json", r#"{"mount":"secret"}"#),
        ])
        .await;
    store_res.assert_redirect_to("/vault-providers");

    let provider = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user.id))
        .first()
        .await?
        .expect("vault provider should exist");

    assert_eq!(provider.name, "prod-vault");
    assert_eq!(provider.provider_type, "HASHICORP");
    assert_eq!(provider.auth_token.to_string(), "hvs.secret-token");

    let update_res = app
        .patch(format!("/vault-providers/{}", provider.id))
        .acting_as(&user)
        .form([
            ("name", "prod-vault-v2"),
            ("provider_type", "HASHICORP"),
            ("api_url", ""),
            ("auth_token", ""),
            ("namespace", ""),
            ("config_json", r#"{"project":"api","config":"prd"}"#),
        ])
        .await;
    update_res.assert_redirect_to("/vault-providers");

    let updated = VaultProvider::find(provider.id).await?.unwrap();
    assert_eq!(updated.name, "prod-vault-v2");
    assert_eq!(updated.provider_type, "HASHICORP");
    assert_eq!(updated.auth_token.to_string(), "hvs.secret-token");

    let delete_res = app
        .delete(format!("/vault-providers/{}", provider.id))
        .acting_as(&user)
        .await;
    delete_res.assert_redirect_to("/vault-providers");

    assert!(VaultProvider::find(provider.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn patching_a_vault_provider_keeps_the_fields_left_out(app: Application) -> laravel::Result<()> {
    let user = laravel::model::create!(User {
        name: "Partial",
        email: "partial-vault@example.com",
        password: "password123",
    })
    .await?;
    let provider = laravel::model::create!(VaultProvider {
        user_id: user.id,
        name: "vault",
        provider_type: "HASHICORP",
        api_url: Some("https://vault.example.com"),
        auth_token: "token",
        namespace: Some("team"),
        config_json: Some(r#"{"mount":"kv"}"#),
    })
    .await?;

    app.patch(format!("/vault-providers/{}", provider.id))
        .acting_as(&user)
        .json(serde_json::json!({ "name": "renamed" }))
        .await
        .assert_redirect_to("/vault-providers");

    let updated = VaultProvider::find_or_fail(provider.id).await?;
    assert_eq!(updated.name, "renamed");
    assert_eq!(updated.api_url.as_deref(), Some("https://vault.example.com"));
    assert_eq!(updated.namespace.as_deref(), Some("team"));
    assert_eq!(updated.config_json.as_deref(), Some(r#"{"mount":"kv"}"#));
    assert_eq!(updated.auth_token.to_string(), "token");

    Ok(())
}

#[laravel::test]
async fn a_credential_sent_in_the_config_is_stored_encrypted_and_never_shown(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Secrets",
        email: "config-secret@example.com",
        password: "password123",
    })
    .await?;

    app.post("/vault-providers")
        .acting_as(&user)
        .form([
            ("name", "aws"),
            ("provider_type", "AWS"),
            (
                "config_json",
                r#"{"region":"eu-west-1","secretAccessKey":"very-secret"}"#,
            ),
        ])
        .await
        .assert_redirect_to("/vault-providers");

    let provider = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user.id))
        .first()
        .await?
        .expect("vault provider should exist");
    assert_eq!(provider.auth_token.to_string(), "very-secret");
    assert_eq!(provider.config_json.as_deref(), Some(r#"{"region":"eu-west-1"}"#));

    let legacy = create!(VaultProvider {
        user_id: user.id,
        name: "legacy",
        provider_type: "DOPPLER",
        api_url: None::<String>,
        auth_token: "",
        namespace: None::<String>,
        config_json: Some(r#"{"serviceToken":"old-secret"}"#),
    })
    .await?;
    let page = app.get("/vault-providers").acting_as(&user).await;
    page.assert_ok()
        .assert_dont_see("old-secret")
        .assert_dont_see("very-secret");

    app.patch(format!("/vault-providers/{}", legacy.id))
        .acting_as(&user)
        .json(serde_json::json!({ "name": "renamed" }))
        .await
        .assert_redirect_to("/vault-providers");
    let updated = VaultProvider::find_or_fail(legacy.id).await?;
    assert_eq!(updated.auth_token.to_string(), "old-secret");
    assert_eq!(updated.config_json.as_deref(), Some("{}"));

    Ok(())
}

async fn hashicorp(user: &User, name: &str, api_url: &str) -> laravel::Result<VaultProvider> {
    create!(VaultProvider {
        user_id: user.id,
        name: name,
        provider_type: "HASHICORP",
        api_url: Some(api_url.to_string()),
        auth_token: "stored-token",
        namespace: None::<String>,
        config_json: None::<String>,
    })
    .await
}

#[laravel::test]
async fn testing_an_edit_with_a_blank_token_uses_the_stored_one(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let provider = hashicorp(&user, "store", "http://vault.test:8200").await?;
    let http = client::fake().with("*", client::response().json(json!({"data": {}})));
    let body = |provider_type: &str| {
        json!({
            "id": provider.id,
            "provider_type": provider_type,
            "api_url": "http://vault.test:8200",
            "auth_token": "",
        })
    };

    let outcome: serde_json::Value = app
        .post("/vault-providers/test")
        .acting_as(&user)
        .json(body("HASHICORP"))
        .await
        .json();
    assert_eq!(outcome["ok"], true, "{outcome}");
    http.assert_sent(|request| request.header("x-vault-token") == Some("stored-token"));

    // Neither another user nor another vendor gets the stored credential.
    app.post("/vault-providers/test")
        .acting_as(&other)
        .json(body("HASHICORP"))
        .await
        .assert_forbidden();
    let outcome: serde_json::Value = app
        .post("/vault-providers/test")
        .acting_as(&user)
        .json(body("DOPPLER"))
        .await
        .json();
    assert_eq!(outcome["ok"], false, "{outcome}");

    Ok(())
}

#[laravel::test]
async fn a_referenced_vault_provider_cannot_be_renamed_or_deleted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let short = hashicorp(&user, "prod", "http://vault.test:8200").await?;
    let used = hashicorp(&user, "prod.eu", "http://vault.test:8200").await?;
    let project = create!(Project {
        user_id: user.id,
        name: "shop",
        slug: "shop",
    })
    .await?;
    create!(Environment {
        project_id: project.id,
        name: "production",
        env_vars_encrypted: Some("KEY=${{vault.prod.eu.app:key}}"),
    })
    .await?;

    app.patch(format!("/vault-providers/{}", used.id))
        .acting_as(&user)
        .form([("name", "renamed")])
        .await
        .assert_invalid(&["name"]);
    app.delete(format!("/vault-providers/{}", used.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/vault-providers");
    assert_eq!(VaultProvider::find_or_fail(used.id).await?.name, "prod.eu");

    app.get("/vault-providers")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals(&format!("usage.{}.0", used.id), "environment shop/production");

    // The longer name owns the reference, so the shorter one is free to go.
    app.delete(format!("/vault-providers/{}", short.id))
        .acting_as(&user)
        .await;
    assert!(VaultProvider::find(short.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn saving_variables_rejects_broken_vault_references(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    hashicorp(&user, "store", "http://vault.test:8200").await?;
    let project = create!(Project {
        user_id: user.id,
        name: "shop",
        slug: "shop",
    })
    .await?;
    let environment = create!(Environment {
        project_id: project.id,
        name: "production",
    })
    .await?;
    let path = format!("/environments/{}/variables", environment.id);

    for broken in [
        "A=${{vault.missing.key}}",
        "A=${{vault.store.}}",
        "A=${{vault.store.key",
    ] {
        app.patch(&path)
            .acting_as(&user)
            .form([("env_vars", broken)])
            .await
            .assert_invalid(&["env_vars"]);
    }
    // Comments and overridden lines never reach a deployment.
    app.patch(&path)
        .acting_as(&user)
        .form([(
            "env_vars",
            "# A=${{vault.gone.key}}\nB=${{vault.gone.key}}\nB=${{vault.store.app:key}}",
        )])
        .await
        .assert_redirect_to(format!("/projects/{}", project.id));

    Ok(())
}

#[laravel::test]
async fn a_vault_provider_keeps_its_type_and_rejects_unusable_input(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (name, provider_type, field) in [
        ("prod vault", "HASHICORP", "name"),
        ("prod}}", "HASHICORP", "name"),
        ("prod.vault", "HASHICORP", "name"),
        ("prod-vault", "KEYCHAIN", "provider_type"),
    ] {
        app.post("/vault-providers")
            .acting_as(&user)
            .json(json!({ "name": name, "provider_type": provider_type }))
            .await
            .assert_invalid(&[field]);
    }

    // Saved before the name rule, so it can still be edited but not renamed to another bad name.
    let provider = create!(VaultProvider {
        user_id: user.id,
        name: "old vault",
        provider_type: "HASHICORP",
        api_url: None::<String>,
        auth_token: "hvs.token",
        namespace: None::<String>,
        config_json: None::<String>,
    })
    .await?;
    let patch = async |body: serde_json::Value| {
        app.patch(format!("/vault-providers/{}", provider.id))
            .acting_as(&user)
            .json(body)
            .await
    };

    patch(json!({ "name": "old vault", "provider_type": "DOPPLER" }))
        .await
        .assert_invalid(&["provider_type"]);
    patch(json!({ "name": "new vault" })).await.assert_invalid(&["name"]);
    patch(json!({ "name": "old vault", "provider_type": "hashicorp" }))
        .await
        .assert_redirect_to("/vault-providers");

    let saved = VaultProvider::find_or_fail(provider.id).await?;
    assert_eq!(saved.provider_type, "HASHICORP");
    assert_eq!(saved.auth_token.to_string(), "hvs.token");

    Ok(())
}
