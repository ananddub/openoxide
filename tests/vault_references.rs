use app::models::{User, VaultProvider};
use app::services::vault::{Connection, resolve_references, test_connection};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn owner_with_vault(email: &str, provider_type: &str) -> laravel::Result<User> {
    let user = create!(User {
        name: "Vault Owner",
        email: email,
        password: "password123",
    })
    .await?;
    create!(VaultProvider {
        user_id: user.id,
        name: "prod.vault",
        provider_type: provider_type,
        api_url: Some("http://vault.test:8200/"),
        auth_token: "root-token",
        namespace: None::<String>,
        config_json: Some(r#"{"mount":"kv"}"#),
    })
    .await?;
    Ok(user)
}

#[laravel::test]
async fn references_resolve_from_the_owners_vault(_app: Application) -> laravel::Result<()> {
    let user = owner_with_vault("refs@example.com", "HASHICORP").await?;
    let http = client::fake().with(
        "vault.test:8200/v1/kv/data/app/db",
        json!({"data": {"data": {"password": "p$ss #word's"}}}),
    );
    let env =
        "A=1\n# ${{vault.gone.x:y}}\nDB=${{vault.gone.x:y}}\nDB=pg://u:${{vault.prod.vault.app/db:password}}@host";

    let (text, secrets) = resolve_references(user.id, env, false).await.unwrap();
    assert_eq!(text, "A=1\n# ${{vault.gone.x:y}}\nDB=pg://u:p$ss #word's@host");
    assert_eq!(secrets, ["p$ss #word's"]);
    http.assert_sent(|request| request.has_header("x-vault-token", "root-token"));

    let (text, _) = resolve_references(user.id, "P=\"${{vault.prod.vault.app/db:password}}\"", true)
        .await
        .unwrap();
    assert_eq!(text, r"P='p$ss #word\'s'");

    Ok(())
}

#[laravel::test]
async fn unresolvable_references_are_errors(_app: Application) -> laravel::Result<()> {
    let user = owner_with_vault("bad-refs@example.com", "HASHICORP").await?;
    let other = create!(User {
        name: "Other",
        email: "other-refs@example.com",
        password: "password123",
    })
    .await?;
    let _http = client::fake()
        .with("*/data/app/db", json!({"data": {"data": {}}}))
        .with("*", 404);

    for (owner, value, expected) in [
        (other.id, "${{vault.prod.vault.app/db:password}}", "no vault provider"),
        (user.id, "${{vault.prod.vault.app/db}}", "<path>:<field>"),
        (user.id, "${{vault.prod.vault.app/db:password}}", "no field"),
        (user.id, "${{vault.prod.vault.nope:password}}", "HTTP 404"),
        (user.id, "${{vault.prod.vault.app/db:password", "unterminated"),
    ] {
        let error = resolve_references(owner, &format!("K={value}"), false)
            .await
            .unwrap_err();
        assert!(error.starts_with("K: ") && error.contains(expected), "{error}");
    }

    let unknown = owner_with_vault("unknown@example.com", "KEEPASS").await?;
    let error = resolve_references(unknown.id, "K=${{vault.prod.vault.a:b}}", false)
        .await
        .unwrap_err();
    assert!(error.contains("unsupported"), "{error}");

    Ok(())
}

#[laravel::test]
async fn connection_test_rejects_a_bad_token(_app: Application) -> laravel::Result<()> {
    let _http = client::fake().with("vault.test/v1/auth/token/lookup-self", 403);

    let outcome = test_connection(&Connection {
        provider_type: "HASHICORP",
        api_url: Some("http://vault.test"),
        auth_token: "wrong",
        namespace: None,
        config_json: None,
    })
    .await;
    assert!(outcome.unwrap_err().contains("403"));

    Ok(())
}
