use app::actions;
use app::jobs::InstallCertificate;
use app::models::{Certificate, CertificateRenewal, InAppNotification, Server, User};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;

const TEST_CERT_PEM: &str = "-----BEGIN CERTIFICATE-----\nMIIBkTCB+wIJAKH\n-----END CERTIFICATE-----";
const TEST_KEY_PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIIBVQIBADANBgkqhkiG\n-----END PRIVATE KEY-----";
const RENEWED_CERT_PEM: &str = "-----BEGIN CERTIFICATE-----\nMIIBkTCB+wIJAKRENEWED\n-----END CERTIFICATE-----";
const RENEWED_KEY_PEM: &str = "-----BEGIN PRIVATE KEY-----\nMIIBVQIBADANRENEWED\n-----END PRIVATE KEY-----";

#[laravel::test]
async fn user_can_manage_certificates(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Cert Owner",
        email: "certs@example.com",
        password: "password123",
    })
    .await?;

    let other = create!(User {
        name: "Other User",
        email: "other-certs@example.com",
        password: "password123",
    })
    .await?;

    let server = create!(Server {
        user_id: user.id,
        name: "Production",
        host: "prod.example.com",
    })
    .await?;

    app.get("/certificates").await.assert_redirect_to("/login");
    app.post("/certificates").await.assert_redirect_to("/login");

    let store_res = app
        .post("/certificates")
        .acting_as(&user)
        .json(json!({
            "name": "Production Wildcard",
            "certificate_path": "production-wildcard",
            "certificate_data": TEST_CERT_PEM,
            "private_key": TEST_KEY_PEM,
            "auto_renew": true,
            "server_id": server.id,
        }))
        .await;
    store_res.assert_redirect_to("/certificates");

    let cert = Certificate::query()
        .filter(Certificate::user_id.eq(user.id))
        .first()
        .await?
        .expect("certificate should exist");

    assert_eq!(cert.name, "Production Wildcard");
    assert_eq!(cert.certificate_path, "production-wildcard");
    assert!(cert.auto_renew);
    assert_eq!(cert.server_id, Some(server.id));
    assert_eq!(cert.private_key_encrypted.to_string(), TEST_KEY_PEM);

    app.get("/certificates")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Certificates")
        .equals("certificates.0.id", cert.id)
        .equals("certificates.0.certificate_data", TEST_CERT_PEM)
        .equals("certificates.0.has_private_key", true)
        .missing("certificates.0.private_key_encrypted")
        .missing("certificates.0.private_key")
        .equals("servers.0.id", server.id)
        .equals("servers.1.name", "localhost")
        .equals("servers.1.is_local", true);

    app.get("/certificates")
        .acting_as(&other)
        .await
        .assert_inertia()
        .equals("certificates", json!([]))
        .equals("servers.0.name", "localhost")
        .missing("servers.1");

    // Update without replacing private key preserves the existing encrypted key.
    app.patch(format!("/certificates/{}", cert.id))
        .acting_as(&user)
        .json(json!({
            "name": "Production Wildcard Updated",
            "certificate_data": TEST_CERT_PEM,
            "private_key": "",
            "auto_renew": false,
            "server_id": server.id,
        }))
        .await
        .assert_redirect_to("/certificates");

    let updated = Certificate::find(cert.id).await?.expect("certificate should exist");
    assert_eq!(updated.name, "Production Wildcard Updated");
    assert!(!updated.auto_renew);
    assert_eq!(updated.server_id, Some(server.id));
    assert_eq!(updated.private_key_encrypted.to_string(), TEST_KEY_PEM);

    app.patch(format!("/certificates/{}", cert.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed Only" }))
        .await
        .assert_redirect_to("/certificates");
    let renamed = Certificate::find_or_fail(cert.id).await?;
    assert_eq!(renamed.name, "Renamed Only");
    assert_eq!(renamed.server_id, Some(server.id));
    assert_eq!(renamed.certificate_data, TEST_CERT_PEM);
    assert_eq!(renamed.auto_renew, updated.auto_renew);

    app.get(format!("/certificates/{}/renewals", cert.id))
        .await
        .assert_redirect_to("/login");
    app.post(format!("/certificates/{}/renewals", cert.id))
        .await
        .assert_redirect_to("/login");
    app.patch(format!("/certificates/{}", cert.id))
        .await
        .assert_redirect_to("/login");
    app.delete(format!("/certificates/{}", cert.id))
        .await
        .assert_redirect_to("/login");

    // Other user cannot access renewals, renew, update, or delete.
    app.get(format!("/certificates/{}/renewals", cert.id))
        .acting_as(&other)
        .await
        .assert_forbidden();
    app.post(format!("/certificates/{}/renewals", cert.id))
        .acting_as(&other)
        .json(json!({
            "certificate_data": RENEWED_CERT_PEM,
            "private_key": RENEWED_KEY_PEM,
        }))
        .await
        .assert_forbidden();
    app.patch(format!("/certificates/{}", cert.id))
        .acting_as(&other)
        .json(json!({
            "name": "Hijacked",
            "certificate_data": TEST_CERT_PEM,
        }))
        .await
        .assert_forbidden();
    app.delete(format!("/certificates/{}", cert.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    // Owner can renew and inspect renewal history.
    app.post(format!("/certificates/{}/renewals", cert.id))
        .acting_as(&user)
        .json(json!({
            "certificate_data": RENEWED_CERT_PEM,
            "private_key": RENEWED_KEY_PEM,
        }))
        .await
        .assert_status(201)
        .assert_json_path("status", "succeeded");

    let renewed = Certificate::find(cert.id).await?.expect("certificate should exist");
    assert_eq!(renewed.certificate_data, RENEWED_CERT_PEM);
    assert_eq!(renewed.private_key_encrypted.to_string(), RENEWED_KEY_PEM);

    let renewals_res = app
        .get(format!("/certificates/{}/renewals", cert.id))
        .acting_as(&user)
        .await;
    renewals_res
        .assert_ok()
        .assert_json_path("results.0.certificate_id", cert.id)
        .assert_json_path("results.0.status", "succeeded")
        .assert_json_path("next_page_token", serde_json::Value::Null);

    let renewal_count = CertificateRenewal::query()
        .filter(CertificateRenewal::certificate_id.eq(cert.id))
        .count()
        .await?;
    assert_eq!(renewal_count, 1);

    app.delete(format!("/certificates/{}", cert.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/certificates");

    assert!(Certificate::find(cert.id).await?.is_none());
    app.assert_database_count("certificate_renewals", 0).await;

    Ok(())
}

#[laravel::test]
async fn certificates_reject_invalid_input_and_foreign_servers(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let foreign_server = create!(Server {
        user_id: other.id,
        name: "Other server",
        host: "other.example.com",
    })
    .await?;
    let cert = create!(Certificate {
        user_id: owner.id,
        name: "Existing",
        certificate_path: "existing",
        certificate_data: TEST_CERT_PEM,
        private_key_encrypted: TEST_KEY_PEM,
    })
    .await?;
    let valid = json!({
        "name": "Staging",
        "certificate_path": "staging",
        "certificate_data": TEST_CERT_PEM,
        "private_key": TEST_KEY_PEM,
    });

    for (field, value) in [
        ("name", json!("Existing")),
        ("certificate_path", json!("Existing!!")),
        ("certificate_path", json!("!!!")),
        ("certificate_data", json!("invalid")),
        ("private_key", json!("invalid")),
        ("server_id", json!(foreign_server.id)),
    ] {
        let mut data = valid.clone();
        data[field] = value;
        app.post("/certificates")
            .acting_as(&owner)
            .json(data)
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }

    let staged = create!(Certificate {
        user_id: owner.id,
        name: "Staging",
        certificate_path: "staging",
        certificate_data: TEST_CERT_PEM,
        private_key_encrypted: TEST_KEY_PEM,
    })
    .await?;

    for (field, value) in [
        ("certificate_path", json!("Existing!!")),
        ("certificate_path", json!("!!!")),
        ("certificate_path", json!("x".repeat(121))),
        ("server_id", json!(foreign_server.id)),
    ] {
        let mut data = valid.clone();
        data[field] = value;
        app.patch(format!("/certificates/{}", staged.id))
            .acting_as(&owner)
            .json(data)
            .await
            .assert_unprocessable()
            .assert_invalid(&[field]);
    }

    app.post(format!("/certificates/{}/renewals", cert.id))
        .acting_as(&owner)
        .json(json!({"certificate_data": RENEWED_CERT_PEM, "private_key": "invalid"}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["private_key"]);

    app.assert_database_count("certificates", 2).await;
    app.assert_database_count("certificate_renewals", 0).await;
    assert_eq!(Certificate::find_or_fail(staged.id).await?.certificate_path, "staging");
    assert_eq!(
        Certificate::find_or_fail(cert.id).await?.certificate_data,
        TEST_CERT_PEM
    );

    Ok(())
}

#[laravel::test]
async fn self_signed_certificates_are_installed_and_renewed_before_they_expire(
    app: Application,
) -> laravel::Result<()> {
    let user = create!(User {
        name: "Renewer",
        email: "renew@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "edge",
        host: "edge.example.com",
    })
    .await?;
    let queue = queue::fake();

    app.post("/certificates")
        .acting_as(&user)
        .json(json!({
            "name": "edge",
            "certificate_path": "edge",
            "source": "self_signed",
            "certificate_data": "",
            "private_key": "",
            "domains": "app.example.com, *.example.com",
            "auto_renew": true,
            "server_id": server.id,
        }))
        .await
        .assert_redirect_to("/certificates");
    let mut certificate = Certificate::query().first().await?.expect("certificate");
    assert!(certificate.certificate_data.contains("BEGIN CERTIFICATE"));
    assert_eq!(certificate.install_status.as_deref(), Some("pending"));
    queue.assert_pushed_times::<InstallCertificate>(1);

    actions::certificates::renew_due().await?;
    queue.assert_pushed_times::<InstallCertificate>(1);

    let first = certificate.certificate_data.clone();
    update!(certificate {
        expires_at: Some(laravel::now()),
    })
    .await?;
    actions::certificates::renew_due().await?;

    let renewed = Certificate::find_or_fail(certificate.id).await?;
    assert_ne!(renewed.certificate_data, first);
    queue.assert_pushed_times::<InstallCertificate>(2);
    assert!(InAppNotification::query().exists().await?);

    Ok(())
}
