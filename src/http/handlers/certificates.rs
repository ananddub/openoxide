use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::Json;
use laravel::http::StatusCode;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions;
use crate::events::AuditRecorded;
use crate::http::dto::certificates::{
    CertificateServerOption, CertificateView, RenewCertificate, StoreCertificate, UpdateCertificate,
};
use crate::http::dto::pagination::{PageQuery, ResultList};
use crate::jobs::RemoveCertificate;
use crate::models::{Certificate, CertificatePolicy, CertificateRenewal, Server, User, Workspace};
use crate::services::certificates::{Pair, PairError, check_pair, expiry, parse_domains, self_signed};
use crate::services::local_server;

fn slugify_path(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

fn to_view(cert: Certificate) -> CertificateView {
    let has_private_key = !cert.private_key_encrypted.to_string().trim().is_empty();
    CertificateView {
        id: cert.id,
        name: cert.name,
        certificate_path: cert.certificate_path,
        certificate_data: cert.certificate_data,
        has_private_key,
        auto_renew: cert.auto_renew,
        server_id: cert.server_id,
        source: cert.source,
        domains: cert.domains,
        expires_at: cert.expires_at,
        install_status: cert.install_status,
        install_error: cert.install_error,
        installed_at: cert.installed_at,
        created_at: cert.created_at,
        updated_at: cert.updated_at,
    }
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    local_server::ensure(&user).await?;

    let (certificates, servers) = tokio::try_join!(
        Certificate::query()
            .filter(crate::in_workspace!(Certificate, scope))
            .order_by(Certificate::id.desc())
            .get(),
        Server::query()
            .filter(crate::in_workspace!(Server, scope))
            .order_by(Server::name.asc())
            .get(),
    )?;

    let views: Vec<CertificateView> = certificates.into_iter().map(to_view).collect();
    let server_options: Vec<CertificateServerOption> = servers
        .into_iter()
        .map(|s| CertificateServerOption {
            id: s.id,
            name: s.name,
            host: s.host,
            os_info: s.os_info,
            is_local: s.is_local,
        })
        .collect();

    Ok(inertia::render(
        "Certificates",
        props! {
            certificates => views,
            servers => server_options,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreCertificate>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let name = form.name.as_str();
    let cert_path = slugify_path(&form.certificate_path);
    if cert_path.is_empty() {
        invalid!(certificate_path => "Directory slug must contain letters or numbers.");
    }

    let (source, domains, pair) = match form.source.as_deref() {
        Some("self_signed") => {
            let domains = domain_list(form.domains.as_deref())?;
            let pair = generate(&domains)?;
            ("self_signed", Some(domains), pair)
        }
        _ => {
            let certificate_data = form.certificate_data.clone().unwrap_or_default();
            let private_key = form.private_key.clone().unwrap_or_default();
            ensure_pair(&certificate_data, &private_key)?;
            let pair = Pair {
                certificate: certificate_data,
                private_key,
            };
            ("custom", None, pair)
        }
    };

    if Certificate::query()
        .filter(crate::in_workspace!(Certificate, scope) & Certificate::certificate_path.eq(&cert_path))
        .exists()
        .await?
    {
        invalid!(certificate_path => "A certificate with this directory already exists.");
    }

    Server::ensure_owned(user.id, form.server_id).await?;

    let certificate = create!(Certificate {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        server_id: form.server_id,
        name: name,
        certificate_path: &cert_path,
        certificate_data: pair.certificate.as_str(),
        private_key_encrypted: pair.private_key.as_str(),
        auto_renew: form.auto_renew,
        source: source,
        domains: domains,
        expires_at: expiry(&pair.certificate),
    })
    .await?;
    if certificate.server_id.is_some() {
        actions::certificates::queue_install(certificate.id).await?;
    }

    AuditRecorded::emit(
        &user,
        "certificate.created",
        "infrastructure",
        "certificate",
        Some(name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Certificate saved."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut certificate: Certificate,
    Valid(form): Valid<UpdateCertificate>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    user.authorize(CertificatePolicy::update, &certificate).await?;

    let name = form.name.present().cloned().unwrap_or_else(|| certificate.name.clone());
    let cert_data = match form.certificate_data.present() {
        Some(data) => data.clone(),
        None => certificate.certificate_data.clone(),
    };

    let private_key = match form.private_key.as_deref() {
        Some(key) => key.to_string(),
        None => certificate.private_key_encrypted.to_string(),
    };

    let cert_path = match form.certificate_path.as_deref() {
        Some(path) => {
            let path = slugify_path(path);
            if path.is_empty() {
                invalid!(certificate_path => "Directory slug must contain letters or numbers.");
            }
            if path != certificate.certificate_path
                && Certificate::query()
                    .filter(crate::in_workspace!(Certificate, scope) & Certificate::certificate_path.eq(&path))
                    .exists()
                    .await?
            {
                invalid!(certificate_path => "A certificate with this directory already exists.");
            }
            path
        }
        None => certificate.certificate_path.clone(),
    };

    let server_id = match form.server_id.present() {
        Some(&sent) => {
            Server::ensure_owned(user.id, sent).await?;
            sent
        }
        None => certificate.server_id,
    };
    let auto_renew = form.auto_renew.present().copied().unwrap_or(certificate.auto_renew);

    let (domains, cert_data, private_key) = match form.domains.as_deref() {
        Some(sent) if certificate.is_self_signed() => {
            let domains = domain_list(Some(sent))?;
            if Some(&domains) == certificate.domains.as_ref() {
                (Some(domains), cert_data, private_key)
            } else {
                let pair = generate(&domains)?;
                (Some(domains), pair.certificate, pair.private_key)
            }
        }
        _ => (certificate.domains.clone(), cert_data, private_key),
    };
    // An untouched pair is left alone, so a record saved before this check can still be edited.
    if cert_data.trim() != certificate.certificate_data.trim()
        || private_key.trim() != certificate.private_key_encrypted.trim()
    {
        ensure_pair(&cert_data, &private_key)?;
    }
    let reinstall = server_id != certificate.server_id
        || cert_path != certificate.certificate_path
        || cert_data != certificate.certificate_data
        || private_key != *certificate.private_key_encrypted;
    let expires_at = expiry(&cert_data);

    update!(certificate {
        server_id: server_id,
        name: &name,
        certificate_path: &cert_path,
        certificate_data: &cert_data,
        private_key_encrypted: &private_key,
        auto_renew: auto_renew,
        domains: domains,
        expires_at: expires_at,
    })
    .await?;
    if reinstall {
        actions::certificates::queue_install(certificate.id).await?;
    }

    AuditRecorded::emit(
        &user,
        "certificate.updated",
        "infrastructure",
        "certificate",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Certificate updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, certificate: Certificate) -> laravel::Result<Redirect> {
    user.authorize(CertificatePolicy::delete, &certificate).await?;
    let name = certificate.name.clone();
    let installed = certificate.installed_server_id.map(|server_id| RemoveCertificate {
        certificate_id: certificate.id,
        server_id,
    });
    certificate.delete().await?;
    if let Some(removal) = installed {
        removal.dispatch().await?;
    }

    AuditRecorded::emit(
        &user,
        "certificate.deleted",
        "infrastructure",
        "certificate",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Certificate deleted."))
}

pub async fn renewals(
    Authenticated(user): Authenticated<User>,
    certificate: Certificate,
    Query(q): Query<PageQuery>,
) -> laravel::Result<Json<ResultList<CertificateRenewal>>> {
    user.authorize(CertificatePolicy::view, &certificate).await?;

    let page = CertificateRenewal::query()
        .filter(CertificateRenewal::certificate_id.eq(certificate.id))
        .order_by(CertificateRenewal::id.desc())
        .cursor_paginate(q.page_size())
        .cursor(q.page_token.as_deref())
        .await?;
    Ok(Json(ResultList::from_page(page)))
}

pub async fn store_renewal(
    Authenticated(user): Authenticated<User>,
    mut certificate: Certificate,
    Valid(form): Valid<RenewCertificate>,
) -> laravel::Result<(StatusCode, Json<CertificateRenewal>)> {
    user.authorize(CertificatePolicy::update, &certificate).await?;

    let cert_data = form.certificate_data.as_str();
    let private_key = form.private_key.as_str();
    ensure_pair(cert_data, private_key)?;

    let cert_id = certificate.id;
    let cert_name = certificate.name.clone();

    let renewal = db::transaction(async |_| {
        update!(certificate {
            certificate_data: cert_data,
            private_key_encrypted: private_key,
            expires_at: expiry(cert_data),
        })
        .await?;

        let now = laravel::now();
        create!(CertificateRenewal {
            certificate_id: cert_id,
            user_id: user.id,
            status: "succeeded",
            error: None::<String>,
            started_at: &now,
            finished_at: Some(now),
        })
        .await
    })
    .await?;
    actions::certificates::queue_install(cert_id).await?;

    AuditRecorded::emit(
        &user,
        "certificate.renewed",
        "infrastructure",
        "certificate",
        Some(&cert_name),
        None,
    )
    .await;

    Ok((StatusCode::CREATED, Json(renewal)))
}

fn ensure_pair(certificate_pem: &str, private_key_pem: &str) -> laravel::Result<()> {
    match check_pair(certificate_pem, private_key_pem) {
        Ok(()) => Ok(()),
        Err(PairError::Certificate(message)) => invalid!(certificate_data => message),
        Err(PairError::PrivateKey(message)) => invalid!(private_key => message),
    }
}

fn domain_list(domains: Option<&str>) -> laravel::Result<String> {
    let Some(names) = parse_domains(domains.unwrap_or_default()) else {
        invalid!(domains => "Enter at least one valid domain, such as example.com or *.example.com.");
    };
    Ok(names.join(", "))
}

fn generate(domains: &str) -> laravel::Result<Pair> {
    self_signed(domains).map_err(|error| laravel::Error::msg(format!("Could not generate the certificate: {error}")))
}
