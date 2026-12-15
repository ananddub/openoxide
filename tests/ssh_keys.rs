use std::collections::BTreeMap;

use app::models::{GitProvider, SshKey, User};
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

/// A throwaway key whose passphrase is `secretpass`.
const ENCRYPTED_KEY: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABDUQF2NtH
XvrYMkRAXayuGEAAAAIAAAAAEAAAAzAAAAC3NzaC1lZDI1NTE5AAAAIBOiFA1crtn19jxo
JYSWN2u7GBGVANjbrlQ8nvsNRSM/AAAAkHZCI8BwBcZQWrFJJfo1xPkRhMsqB+apWbtLQf
/ccxGVjhbeuaNa2uLkbvvfMe2gsfnyh14Lfb3/3dMKh1waK2MwVGS2cMx2ONfmHVQ/cyWs
VHv0+sgU6CNJBl4akPHkm8uroGisb3XQ6qlZLYB4uimfRL1eny/Y2aoUL6e7O93690Iay8
F2dpYboAafn1W/Dw==
-----END OPENSSH PRIVATE KEY-----
";

#[laravel::test]
async fn keys_that_could_not_connect_are_rejected(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let pem = "-----BEGIN RSA PRIVATE KEY-----\nMIIBOgIBAAJBAK\n-----END RSA PRIVATE KEY-----\n";

    for (private_key, reason) in [(ENCRYPTED_KEY, "passphrase"), (pem, "only OpenSSH")] {
        let error = os::ssh::inspect_keypair(private_key, "").expect_err("unusable key");
        assert!(error.to_string().contains(reason), "{error}");

        app.post("/ssh-keys")
            .acting_as(&user)
            .form([("name", "unusable"), ("private_key", private_key)])
            .await
            .assert_invalid(&["private_key"]);
    }

    assert!(!SshKey::query().filter(SshKey::user_id.eq(user.id)).exists().await?);
    Ok(())
}

#[laravel::test]
async fn the_owner_cannot_read_the_local_host_private_key(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/servers").acting_as(&user).await.assert_ok();
    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id) & SshKey::is_local.eq(Some(true)))
        .first_or_fail()
        .await?;

    app.get(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_key_a_git_provider_uses_is_not_deleted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "clone-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");
    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let provider = create!(GitProvider {
        user_id: user.id,
        name: "uses-key",
        provider_type: "gitea",
        ssh_key_id: Some(key.id),
        config_json: &BTreeMap::<String, String>::new(),
        configured: false,
    })
    .await?;

    app.delete(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/ssh-keys");

    assert!(SshKey::find(key.id).await?.is_some());
    assert_eq!(GitProvider::find_or_fail(provider.id).await?.ssh_key_id, Some(key.id));
    Ok(())
}

#[laravel::test]
async fn rsa_2048_keys_can_be_generated(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let response = app
        .post("/ssh-keys/generate")
        .acting_as(&user)
        .json(serde_json::json!({ "key_type": "rsa2048" }))
        .await;
    response.assert_ok();

    let pair: serde_json::Value = response.json();
    let public_key = pair["public_key"].as_str().unwrap_or_default();
    // A 2048-bit public key encodes to about 372 characters.
    assert!(public_key.starts_with("ssh-rsa "));
    assert!((360..400).contains(&public_key.len()), "{}", public_key.len());
    os::ssh::inspect_keypair(pair["private_key"].as_str().unwrap_or_default(), public_key).expect("a usable key");

    Ok(())
}

#[laravel::test]
async fn generated_keys_default_to_rsa_2048(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for body in [serde_json::json!({}), serde_json::json!({ "key_type": "rsa4096" })] {
        let response = app.post("/ssh-keys/generate").acting_as(&user).json(body).await;
        response.assert_ok();

        let pair: serde_json::Value = response.json();
        let public_key = pair["public_key"].as_str().unwrap_or_default();
        assert!(public_key.starts_with("ssh-rsa "));
        assert!((360..400).contains(&public_key.len()), "{}", public_key.len());
    }

    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "default-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");
    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert!(key.public_key.starts_with("ssh-rsa "));

    Ok(())
}
