use laravel::prelude::*;

use crate::actions;
use crate::events::AuditRecorded;
use crate::models::{Certificate, CertificatePolicy, User};

pub async fn store(Authenticated(user): Authenticated<User>, certificate: Certificate) -> laravel::Result<Redirect> {
    user.authorize(CertificatePolicy::update, &certificate).await?;
    if !certificate.is_self_signed() {
        laravel::validation::invalid!(
            source => "Only self-signed certificates can be renewed here. Replace this one with a new PEM pair."
        );
    }
    let name = certificate.name.clone();

    actions::certificates::regenerate(certificate).await?;

    AuditRecorded::emit(
        &user,
        "certificate.renewed",
        "infrastructure",
        "certificate",
        Some(&name),
        None,
    )
    .await;

    Ok(Redirect::back().with("status", "Certificate renewed."))
}
