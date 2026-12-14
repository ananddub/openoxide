use app::models::{User, VaultProvider};
use laravel::model::create;
use laravel::testing::prelude::*;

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
            ("provider_type", "DOPPLER"),
            ("api_url", ""),
            ("auth_token", ""),
            ("namespace", ""),
            ("config_json", r#"{"project":"api","config":"prd"}"#),
        ])
        .await;
    update_res.assert_redirect_to("/vault-providers");

    let updated = VaultProvider::find(provider.id).await?.unwrap();
    assert_eq!(updated.name, "prod-vault-v2");
    assert_eq!(updated.provider_type, "DOPPLER");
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
