use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::mail_providers::{StoreMailProvider, TestMailProviderInput, UpdateMailProvider};
use crate::models::{MailProvider, MailProviderPolicy, User, Workspace};
use crate::services::mail::{self, MailProbe};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let providers = MailProvider::query()
        .filter(crate::in_workspace!(MailProvider, scope))
        .order_by(MailProvider::id.desc())
        .get()
        .await?;

    Ok(inertia::render(
        "Mail",
        props! {
            providers => providers,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreMailProvider>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let name = form.name.as_str();
    let password_encrypted = form.password.as_deref().map(str::trim).filter(|s| !s.is_empty());

    create!(MailProvider {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        name: name,
        kind: &form.kind,
        smtp_host: form.smtp_host.as_deref(),
        smtp_port: form.smtp_port,
        username: form.username.as_deref(),
        password_encrypted: password_encrypted,
        api_key_encrypted: form.api_key.as_deref(),
        encryption: &form.encryption,
        from_address: &form.from_address,
        from_name: form.from_name.as_deref(),
        to_addresses: form.to_addresses.as_deref(),
        is_default: form.is_default,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "mail_provider.created",
        "settings",
        "mail_provider",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Mail provider added."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut provider: MailProvider,
    Valid(form): Valid<UpdateMailProvider>,
) -> laravel::Result<Redirect> {
    user.authorize(MailProviderPolicy::update, &provider).await?;

    let name = form.name.as_str();
    let password_encrypted = form.password.as_deref().map(str::trim).filter(|s| !s.is_empty());

    update!(provider {
        name: name,
        kind: &form.kind,
        smtp_host: form.smtp_host.as_deref(),
        smtp_port: form.smtp_port,
        username: form.username.as_deref(),
        encryption: &form.encryption,
        from_address: &form.from_address,
        from_name: form.from_name.as_deref(),
        to_addresses: form.to_addresses.as_deref(),
        is_default: form.is_default,
    })
    .await?;

    if let Some(pw) = password_encrypted {
        update!(provider {
            password_encrypted: Some(pw),
        })
        .await?;
    }
    if let Some(key) = form.api_key.as_deref() {
        update!(provider {
            api_key_encrypted: Some(key),
        })
        .await?;
    }

    AuditRecorded::emit(
        &user,
        "mail_provider.updated",
        "settings",
        "mail_provider",
        Some(&provider.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Mail provider updated."))
}

pub async fn test_raw(
    Authenticated(_user): Authenticated<User>,
    Valid(form): Valid<TestMailProviderInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let outcome = mail::probe_mail_provider(MailProbe {
        kind: &form.kind,
        smtp_host: form.smtp_host.as_deref(),
        smtp_port: form.smtp_port,
        username: form.username.as_deref(),
        password: form.password.as_deref(),
        api_key: form.api_key.as_deref(),
        from_address: form.from_address.as_deref().unwrap_or(""),
        to_addresses: form.to_addresses.as_deref(),
    })
    .await;

    Ok(Json(outcome.into()))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut provider: MailProvider,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(MailProviderPolicy::update, &provider).await?;

    let password = provider.password_encrypted.as_ref().map(|e| e.to_string());
    let api_key = provider.api_key_encrypted.as_ref().map(|e| e.to_string());

    let outcome = mail::probe_mail_provider(MailProbe {
        kind: &provider.kind,
        smtp_host: provider.smtp_host.as_deref(),
        smtp_port: provider.smtp_port,
        username: provider.username.as_deref(),
        password: password.as_deref(),
        api_key: api_key.as_deref(),
        from_address: &provider.from_address,
        to_addresses: provider.to_addresses.as_deref(),
    })
    .await;
    let result = ConnectionTest::from(outcome);
    update!(provider {
        last_test_status: Some(result.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(result))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, provider: MailProvider) -> laravel::Result<Redirect> {
    user.authorize(MailProviderPolicy::delete, &provider).await?;
    let name = provider.name.clone();
    provider.delete().await?;

    AuditRecorded::emit(
        &user,
        "mail_provider.deleted",
        "settings",
        "mail_provider",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Mail provider deleted."))
}
