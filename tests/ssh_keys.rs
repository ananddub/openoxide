use app::models::{SshKey, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn user_can_manage_ssh_keys(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Key Owner",
        email: "keys@example.com",
        password: "password123",
    })
    .await?;

    let other = create!(User {
        name: "Other User",
        email: "other-keys@example.com",
        password: "password123",
    })
    .await?;

    app.get("/ssh-keys").acting_as(&user).await.assert_ok();

    let gen_res = app
        .post("/ssh-keys/generate")
        .acting_as(&user)
        .json(serde_json::json!({ "key_type": "ed25519" }))
        .await;
    gen_res.assert_ok();

    let store_res = app
        .post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "deploy-key"), ("generate", "true")])
        .await;
    store_res.assert_redirect_to("/ssh-keys");

    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first()
        .await?
        .expect("ssh key should exist");

    assert_eq!(key.name, "deploy-key");
    assert!(key.fingerprint.as_deref().is_some_and(|f| !f.is_empty()));

    // Other user cannot delete this key
    app.delete(format!("/ssh-keys/{}", key.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    app.delete(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/ssh-keys");

    assert!(SshKey::find(key.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_local_host_key_is_never_exposed_in_the_dashboard(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    // Visiting servers provisions the Host server and its internal key.
    app.get("/servers")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("sshKeys", 0);

    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id) & SshKey::is_local.eq(Some(true)))
        .first_or_fail()
        .await?;

    app.get("/ssh-keys")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("keys", 0);

    app.delete(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    app.post("/servers/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "host": "203.0.113.10",
            "port": 22,
            "username": "root",
            "ssh_key_id": key.id,
        }))
        .await
        .assert_not_found();

    assert!(SshKey::find(key.id).await?.is_some());

    Ok(())
}
