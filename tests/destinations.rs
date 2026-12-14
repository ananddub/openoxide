use app::models::{Destination, Project, Service, ServiceBackup, ServiceKind, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn user_can_manage_s3_destinations(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "S3 Tester",
        email: "s3@example.com",
        password: "password123",
    })
    .await?;

    let index_res = app.get("/destinations").acting_as(&user).await;
    index_res.assert_ok();

    let store_res = app
        .post("/destinations")
        .acting_as(&user)
        .form([
            ("name", "Nightly Backups"),
            ("provider", "minio"),
            ("bucket", "openoxide-backups"),
            ("region", "us-east-1"),
            ("endpoint", "https://minio.example.com"),
            ("access_key", "AKIAEXAMPLE"),
            ("secret_access_key", "super-secret-key"),
        ])
        .await;
    store_res.assert_redirect_to("/destinations");

    let dest = Destination::query()
        .filter(Destination::user_id.eq(user.id))
        .first()
        .await?
        .expect("destination should exist");

    assert_eq!(dest.name, "Nightly Backups");
    assert_eq!(dest.provider, "minio");
    assert_eq!(dest.bucket, "openoxide-backups");
    assert_eq!(dest.secret_access_key.to_string(), "super-secret-key");

    let update_res = app
        .patch(format!("/destinations/{}", dest.id))
        .acting_as(&user)
        .form([
            ("name", "Updated Backups"),
            ("provider", "r2"),
            ("bucket", "r2-backups"),
            ("region", "auto"),
            ("endpoint", "https://r2.example.com"),
            ("access_key", "R2ACCESSKEY"),
            ("secret_access_key", ""),
        ])
        .await;
    update_res.assert_redirect_to("/destinations");

    let updated = Destination::find(dest.id).await?.unwrap();
    assert_eq!(updated.name, "Updated Backups");
    assert_eq!(updated.provider, "r2");
    assert_eq!(updated.secret_access_key.to_string(), "super-secret-key");

    app.patch(format!("/destinations/{}", dest.id))
        .acting_as(&user)
        .json(serde_json::json!({ "name": "Renamed Only" }))
        .await
        .assert_redirect_to("/destinations");
    let renamed = Destination::find_or_fail(dest.id).await?;
    assert_eq!(renamed.name, "Renamed Only");
    assert_eq!(renamed.provider, "r2");
    assert_eq!(renamed.region, "auto");
    assert_eq!(renamed.endpoint.as_deref(), Some("https://r2.example.com"));
    assert_eq!(renamed.access_key, "R2ACCESSKEY");

    let delete_res = app.delete(format!("/destinations/{}", dest.id)).acting_as(&user).await;
    delete_res.assert_redirect_to("/destinations");

    assert!(Destination::find(dest.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_destination_holding_backups_is_kept(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let destination = create!(Destination {
        user_id: user.id,
        name: "d",
        provider: "minio",
        bucket: "b",
        region: "us-east-1",
        access_key: "a",
        secret_access_key: "s",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "p",
        slug: "p",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
        kind: ServiceKind::App,
    })
    .await?;
    create!(ServiceBackup {
        service_id: service.id,
        destination_id: Some(destination.id),
        name: "nightly",
        volume_name: "data",
    })
    .await?;

    app.delete(format!("/destinations/{}", destination.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/destinations");
    assert!(Destination::find(destination.id).await?.is_some());

    Ok(())
}

fn fields<'a>(extra: &[(&'a str, &'a str)]) -> Vec<(&'a str, &'a str)> {
    let mut fields = vec![
        ("name", "Encrypted"),
        ("provider", "minio"),
        ("bucket", "b"),
        ("region", "us-east-1"),
        ("endpoint", "https://minio.example.com"),
        ("access_key", "AKIAEXAMPLE"),
        ("secret_access_key", "super-secret-key"),
    ];
    fields.extend_from_slice(extra);
    fields
}

#[laravel::test]
async fn an_encrypting_destination_needs_a_long_enough_key(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for key in ["", "too-short"] {
        app.post("/destinations")
            .acting_as(&user)
            .form(fields(&[("encryption_enabled", "true"), ("encryption_key", key)]))
            .await
            .assert_invalid(&["encryption_key"]);
    }
    assert!(!Destination::query().exists().await?);

    Ok(())
}

#[laravel::test]
async fn an_encryption_key_is_stored_hidden_and_never_replaced(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/destinations")
        .acting_as(&user)
        .form(fields(&[
            ("encryption_enabled", "true"),
            ("encryption_key", "correct horse battery staple"),
        ]))
        .await
        .assert_redirect_to("/destinations");
    let destination = Destination::query().first().await?.unwrap();
    let url = format!("/destinations/{}", destination.id);
    assert!(destination.encryption_enabled);
    assert_eq!(destination.passphrase(), Some("correct horse battery staple"));
    assert!(!serde_json::to_string(&destination)?.contains("horse"));

    app.patch(&url)
        .acting_as(&user)
        .json(serde_json::json!({ "encryption_key": "another key entirely!" }))
        .await
        .assert_status(laravel::http::StatusCode::UNPROCESSABLE_ENTITY);

    // Turning encryption off keeps the key, which older backups still need.
    app.patch(&url)
        .acting_as(&user)
        .json(serde_json::json!({ "encryption_enabled": false }))
        .await
        .assert_redirect_to("/destinations");
    let destination = Destination::find_or_fail(destination.id).await?;
    assert!(!destination.encryption_enabled);
    assert_eq!(destination.passphrase(), Some("correct horse battery staple"));
    assert_eq!(destination.object_suffix(), "");
    assert!(destination.readable("backups/one.tar.bin").is_ok());

    app.patch(&url)
        .acting_as(&user)
        .json(serde_json::json!({ "encryption_enabled": true }))
        .await
        .assert_redirect_to("/destinations");
    assert_eq!(Destination::find_or_fail(destination.id).await?.object_suffix(), ".bin");

    Ok(())
}

#[laravel::test]
async fn enabling_encryption_on_a_saved_destination_needs_a_key(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/destinations")
        .acting_as(&user)
        .form(fields(&[]))
        .await
        .assert_redirect_to("/destinations");
    let destination = Destination::query().first().await?.unwrap();

    app.patch(format!("/destinations/{}", destination.id))
        .acting_as(&user)
        .json(serde_json::json!({ "encryption_enabled": true }))
        .await
        .assert_status(laravel::http::StatusCode::UNPROCESSABLE_ENTITY);
    assert!(!Destination::find_or_fail(destination.id).await?.encryption_enabled);

    Ok(())
}
