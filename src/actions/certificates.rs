use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::jobs::InstallCertificate;
use crate::models::{Certificate, CertificateRenewal, InAppNotification, NotificationLevel};
use crate::services::certificates::{expiry, self_signed};
use crate::services::notifications::{self, NotificationEvent};

/// How long before expiry an `auto_renew` certificate is renewed.
const RENEW_WITHIN_DAYS: i64 = 30;

pub async fn queue_install(certificate_id: u64) -> laravel::Result<()> {
    update!(Certificate::query().filter(Certificate::id.eq(certificate_id) & Certificate::server_id.is_not_null()) {
        install_status: Some("pending"),
        install_error: None::<String>,
        updated_at: laravel::now(),
    })
    .await?;
    InstallCertificate { certificate_id }.dispatch().await?;

    Ok(())
}

/// Replaces a self-signed certificate with a fresh pair for the same names and reinstalls it.
pub async fn regenerate(mut certificate: Certificate) -> laravel::Result<()> {
    let certificate_id = certificate.id;
    let user_id = certificate.user_id;
    let pair = self_signed(certificate.domains.as_deref().unwrap_or_default())
        .map_err(|error| laravel::Error::msg(format!("Could not generate the certificate: {error}")))?;
    let expires_at = expiry(&pair.certificate);

    db::transaction(async |_| {
        update!(certificate {
            certificate_data: pair.certificate.as_str(),
            private_key_encrypted: pair.private_key.as_str(),
            expires_at: expires_at,
        })
        .await?;
        let now = laravel::now();
        create!(CertificateRenewal {
            certificate_id: certificate_id,
            user_id: user_id,
            status: "succeeded",
            error: None::<String>,
            started_at: &now,
            finished_at: Some(now),
        })
        .await
    })
    .await?;

    queue_install(certificate_id).await
}

/// The daily pass: self-signed `auto_renew` certificates close to expiry are renewed, any other
/// expiring one raises a warning, and a failed installation of an `auto_renew` one is tried again.
pub async fn renew_due() -> laravel::Result<()> {
    let soon: Timestamp = (laravel::now() + (RENEW_WITHIN_DAYS * 24).hours()).into();
    let certificates = Certificate::query().get().await?;

    for certificate in certificates {
        let certificate_id = certificate.id;
        let expiring = certificate.expires_at.is_some_and(|at| at <= soon);
        let result = if expiring && certificate.auto_renew && certificate.is_self_signed() {
            let (user_id, name) = (certificate.user_id, certificate.name.clone());
            match regenerate(certificate).await {
                Ok(()) => {
                    let title = format!("Certificate {name} renewed");
                    let detail = "A new self-signed certificate was generated.";
                    InAppNotification::push(
                        user_id,
                        NotificationLevel::Success,
                        &title,
                        detail,
                        Some("/certificates"),
                    )
                    .await;
                    notify_certificate(user_id, &title, detail).await;
                    Ok(())
                }
                Err(error) => Err(error),
            }
        } else {
            let retry = certificate.auto_renew && certificate.install_status.as_deref() == Some("failed");
            let warned = if expiring && certificate.expiry_warned_for != certificate.expires_at {
                warn_expiring(certificate).await
            } else {
                Ok(())
            };
            match warned {
                Ok(()) if retry => queue_install(certificate_id).await,
                other => other,
            }
        };
        // One certificate that cannot be renewed must not hold back the rest.
        if let Err(error) = result {
            tracing::warn!(certificate_id, %error, "certificate was not renewed");
        }
    }

    Ok(())
}

async fn warn_expiring(mut certificate: Certificate) -> laravel::Result<()> {
    let title = format!("Certificate {} is expiring", certificate.name);
    let detail = if certificate.is_self_signed() {
        "Automatic renewal is off. Turn it on or replace the certificate."
    } else {
        "Uploaded certificates cannot be renewed automatically. Replace it with a new PEM pair."
    };
    InAppNotification::push(
        certificate.user_id,
        NotificationLevel::Warning,
        &title,
        detail,
        Some("/certificates"),
    )
    .await;
    notify_certificate(certificate.user_id, &title, detail).await;

    let expires_at = certificate.expires_at;
    update!(certificate {
        expiry_warned_for: expires_at,
    })
    .await?;

    Ok(())
}

pub async fn notify_certificate(user_id: u64, title: &str, detail: &str) {
    notifications::dispatch_alert(
        user_id,
        NotificationEvent::Certificate,
        &format!("[OpenOxide] {title}"),
        detail,
    )
    .await;
}
