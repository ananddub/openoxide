use app::models::{ApiToken, AuditLog, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn a_token_is_shown_once_authenticates_the_api_and_stops_working_once_revoked(
    app: Application,
) -> laravel::Result<()> {
    let owner = user("tokens@example.com").await?;
    let other = user("other-tokens@example.com").await?;

    app.post("/settings/api-tokens")
        .acting_as(&owner)
        .json(json!({ "name": "ci" }))
        .await
        .assert_status(201);
    let record = ApiToken::query().first().await?.expect("token should be stored");
    assert_eq!(record.token_hash.len(), 64);

    app.get("/settings/api-tokens")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("0.name", "ci")
        .assert_json_path("0.prefix", record.prefix.as_str())
        .assert_json_missing_path("0.token_hash")
        .assert_json_missing_path("0.token");

    // The issued plaintext is only in the creation response, so a known one is stored here.
    let plaintext = "oxo_known-test-token";
    create!(ApiToken {
        user_id: owner.id,
        name: "known",
        prefix: "oxo_known-te",
        token_hash: ApiToken::hash(plaintext),
    })
    .await?;
    let known = ApiToken::query()
        .filter(ApiToken::name.eq("known"))
        .first()
        .await?
        .expect("token");

    app.get("/api/v1/deployments")
        .header("accept", "application/json")
        .header("authorization", format!("Bearer {plaintext}"))
        .await
        .assert_ok();
    assert!(ApiToken::find_or_fail(known.id).await?.last_used_at.is_some());
    app.get("/api/v1/deployments")
        .header("accept", "application/json")
        .header("authorization", "Bearer oxo_wrong")
        .await
        .assert_unauthorized();

    app.delete(format!("/settings/api-tokens/{}", known.id))
        .acting_as(&other)
        .await
        .assert_not_found();
    app.delete(format!("/settings/api-tokens/{}", known.id))
        .acting_as(&owner)
        .await
        .assert_status(204);
    app.get("/api/v1/deployments")
        .header("accept", "application/json")
        .header("authorization", format!("Bearer {plaintext}"))
        .await
        .assert_unauthorized();

    let logs = AuditLog::query().filter(AuditLog::user_id.eq(owner.id)).get().await?;
    assert!(logs.iter().any(|l| l.action == "api_token.created"));
    assert!(logs.iter().any(|l| l.action == "api_token.revoked"));

    Ok(())
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Token User",
        email: email,
        password: "password123",
    })
    .await
}
