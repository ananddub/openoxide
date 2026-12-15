use app::actions;
use app::jobs::InstallCertificate;
use app::models::{Certificate, CertificateRenewal, InAppNotification, Server, User};
use app::services::certificates::{Pair, certificate_dir, check_pair, self_signed, tls_config};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;

/// Trimmed as the framework trims request input, so it compares equal once stored.
fn pair() -> Pair {
    let pair = self_signed("example.com").expect("a self-signed pair");
    Pair {
        certificate: pair.certificate.trim().to_string(),
        private_key: pair.private_key.trim().to_string(),
    }
}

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

    let (first, second) = (pair(), pair());

    app.get("/certificates").await.assert_redirect_to("/login");
    app.post("/certificates").await.assert_redirect_to("/login");

    let store_res = app
        .post("/certificates")
        .acting_as(&user)
        .json(json!({
            "name": "Production Wildcard",
            "certificate_path": "production-wildcard",
            "certificate_data": first.certificate,
            "private_key": first.private_key,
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
    assert_eq!(cert.private_key_encrypted.to_string(), first.private_key);

    app.get("/certificates")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Certificates")
        .equals("certificates.0.id", cert.id)
        .equals("certificates.0.certificate_data", first.certificate.as_str())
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
            "certificate_data": first.certificate,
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
    assert_eq!(updated.private_key_encrypted.to_string(), first.private_key);

    app.patch(format!("/certificates/{}", cert.id))
        .acting_as(&user)
        .json(json!({ "name": "Renamed Only" }))
        .await
        .assert_redirect_to("/certificates");
    let renamed = Certificate::find_or_fail(cert.id).await?;
    assert_eq!(renamed.name, "Renamed Only");
    assert_eq!(renamed.server_id, Some(server.id));
    assert_eq!(renamed.certificate_data, first.certificate.as_str());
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
            "certificate_data": second.certificate,
            "private_key": second.private_key,
        }))
        .await
        .assert_forbidden();
    app.patch(format!("/certificates/{}", cert.id))
        .acting_as(&other)
        .json(json!({
            "name": "Hijacked",
            "certificate_data": first.certificate,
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
            "certificate_data": second.certificate,
            "private_key": second.private_key,
        }))
        .await
        .assert_status(201)
        .assert_json_path("status", "succeeded");

    let renewed = Certificate::find(cert.id).await?.expect("certificate should exist");
    assert_eq!(renewed.certificate_data, second.certificate);
    assert_eq!(renewed.private_key_encrypted.to_string(), second.private_key);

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
    let (first, second) = (pair(), pair());
    let cert = create!(Certificate {
        user_id: owner.id,
        name: "Existing",
        certificate_path: "existing",
        certificate_data: first.certificate.as_str(),
        private_key_encrypted: first.private_key.as_str(),
    })
    .await?;
    let valid = json!({
        "name": "Staging",
        "certificate_path": "staging",
        "certificate_data": first.certificate,
        "private_key": first.private_key,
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
        certificate_data: first.certificate.as_str(),
        private_key_encrypted: first.private_key.as_str(),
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
        .json(json!({"certificate_data": second.certificate, "private_key": "invalid"}))
        .await
        .assert_unprocessable()
        .assert_invalid(&["private_key"]);

    app.assert_database_count("certificates", 2).await;
    app.assert_database_count("certificate_renewals", 0).await;
    assert_eq!(Certificate::find_or_fail(staged.id).await?.certificate_path, "staging");
    assert_eq!(
        Certificate::find_or_fail(cert.id).await?.certificate_data,
        first.certificate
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

#[laravel::test]
async fn a_key_that_does_not_match_the_certificate_is_never_saved(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (first, second) = (pair(), pair());
    let queue = queue::fake();

    app.post("/certificates")
        .acting_as(&user)
        .json(json!({
            "name": "mismatch",
            "certificate_path": "mismatch",
            "certificate_data": first.certificate,
            "private_key": second.private_key,
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["private_key"]);
    app.assert_database_count("certificates", 0).await;

    let certificate = create!(Certificate {
        user_id: user.id,
        name: "saved",
        certificate_path: "saved",
        certificate_data: first.certificate.as_str(),
        private_key_encrypted: first.private_key.as_str(),
    })
    .await?;
    let url = format!("/certificates/{}", certificate.id);

    for change in [
        json!({ "private_key": second.private_key }),
        json!({ "certificate_data": second.certificate }),
    ] {
        app.patch(&url)
            .acting_as(&user)
            .json(change)
            .await
            .assert_unprocessable()
            .assert_invalid(&["private_key"]);
    }
    app.post(format!("{url}/renewals"))
        .acting_as(&user)
        .json(json!({ "certificate_data": second.certificate, "private_key": first.private_key }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["private_key"]);

    let kept = Certificate::find_or_fail(certificate.id).await?;
    assert_eq!(kept.certificate_data, first.certificate);
    assert_eq!(kept.private_key_encrypted.to_string(), first.private_key);
    app.assert_database_count("certificate_renewals", 0).await;
    queue.assert_nothing_pushed();

    app.patch(&url)
        .acting_as(&user)
        .json(json!({ "certificate_data": second.certificate, "private_key": second.private_key }))
        .await
        .assert_redirect_to("/certificates");

    Ok(())
}

#[laravel::test]
async fn a_pair_saved_before_the_check_can_still_be_renamed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (first, second) = (pair(), pair());
    let certificate = create!(Certificate {
        user_id: user.id,
        name: "old",
        certificate_path: "old",
        certificate_data: first.certificate.as_str(),
        private_key_encrypted: second.private_key.as_str(),
    })
    .await?;

    app.patch(format!("/certificates/{}", certificate.id))
        .acting_as(&user)
        .json(json!({
            "name": "renamed",
            "certificate_data": first.certificate,
            "private_key": "",
        }))
        .await
        .assert_redirect_to("/certificates");

    Ok(())
}

#[laravel::test]
async fn pkcs1_rsa_keys_and_version_one_certificates_are_accepted(_app: Application) -> laravel::Result<()> {
    let certificate = include_str!("support/certificate_rsa_v1_test.crt");
    let key = include_str!("support/certificate_rsa_test_key.pem");

    assert!(check_pair(certificate, key).is_ok());
    assert!(check_pair(certificate, &pair().private_key).is_err());

    Ok(())
}

#[laravel::test]
async fn an_expiring_certificate_is_warned_about_once_per_expiry(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let pair = pair();
    let mut certificate = create!(Certificate {
        user_id: user.id,
        name: "uploaded",
        certificate_path: "uploaded",
        certificate_data: pair.certificate.as_str(),
        private_key_encrypted: pair.private_key.as_str(),
        auto_renew: false,
        source: "custom",
        expires_at: Some(laravel::now()),
    })
    .await?;

    // An unread twin is merged, so each notice is read before the next pass.
    let read_all = async || {
        update!(InAppNotification::query().filter(InAppNotification::read_at.is_null()) {
            read_at: Some(laravel::now()),
        })
        .await
    };

    actions::certificates::renew_due().await?;
    read_all().await?;
    actions::certificates::renew_due().await?;
    assert_eq!(InAppNotification::query().count().await?, 1);

    let replaced: laravel::time::Timestamp = (laravel::now() + 48.hours()).into();
    certificate = Certificate::find_or_fail(certificate.id).await?;
    update!(certificate {
        expires_at: Some(replaced),
    })
    .await?;
    actions::certificates::renew_due().await?;
    read_all().await?;
    actions::certificates::renew_due().await?;
    assert_eq!(InAppNotification::query().count().await?, 2);

    Ok(())
}

#[test]
fn installed_files_live_in_the_chosen_directory() {
    let dir = certificate_dir(7, "production-wildcard").expect("a safe directory");

    assert_eq!(dir, "openoxide-cert-7/production-wildcard");
    assert!(tls_config(&dir).contains("/certs/openoxide-cert-7/production-wildcard/fullchain.pem"));
    for unsafe_path in ["", "..", "a/b", "/etc", "a b"] {
        assert!(certificate_dir(7, unsafe_path).is_err(), "{unsafe_path}");
    }
}
