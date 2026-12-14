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

    app.patch(format!("/ssh-keys/{}", key.id))
        .acting_as(&other)
        .form([("name", "stolen")])
        .await
        .assert_forbidden();
    app.patch(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .form([("name", "renamed-key")])
        .await
        .assert_redirect_to("/ssh-keys");
    assert_eq!(SshKey::find_or_fail(key.id).await?.name, "renamed-key");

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
async fn user_can_view_and_replace_key_material(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;

    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "material-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");
    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first()
        .await?
        .expect("ssh key should exist");

    app.get(format!("/ssh-keys/{}", key.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    let shown: serde_json::Value = app.get(format!("/ssh-keys/{}", key.id)).acting_as(&user).await.json();
    assert_eq!(shown["public_key"], key.public_key);
    assert!(shown["private_key"].as_str().is_some_and(|k| k.contains("PRIVATE KEY")));

    let (private_key, public_key) = os::ssh::generate_keypair("ed25519").expect("keypair");
    let (_, new_fingerprint) = os::ssh::inspect_keypair(&private_key, &public_key).expect("inspect");

    app.patch(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .form([
            ("name", "rotated-key"),
            ("private_key", private_key.as_str()),
            ("public_key", public_key.as_str()),
        ])
        .await
        .assert_redirect_to("/ssh-keys");

    let updated = SshKey::find_or_fail(key.id).await?;
    assert_eq!(updated.name, "rotated-key");
    assert_eq!(updated.public_key, public_key.trim());
    assert_eq!(updated.private_key_encrypted.to_string().trim(), private_key.trim());
    assert_eq!(updated.fingerprint.as_deref(), Some(new_fingerprint.as_str()));
    assert_ne!(updated.fingerprint, key.fingerprint);

    // A public key that belongs to a different private key is rejected.
    let (_, stranger_public) = os::ssh::generate_keypair("ed25519").expect("keypair");
    app.patch(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .form([("name", "rotated-key"), ("public_key", stranger_public.as_str())])
        .await
        .assert_invalid(&["public_key"]);
    assert_eq!(SshKey::find_or_fail(key.id).await?.public_key, public_key.trim());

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
