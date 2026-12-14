use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::vault::{SaveVaultProvider, TestVaultInput, UpdateVaultProvider};
use crate::models::{User, VaultProvider, VaultProviderPolicy};
use crate::services::vault;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let providers = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user.id))
        .order_by(VaultProvider::id.desc())
        .get()
        .await?;
    let providers: Vec<VaultProvider> = providers
        .into_iter()
        .map(|mut provider| {
            provider.config_json = vault::take_secret(&provider.provider_type, provider.config_json.as_deref()).0;
            provider
        })
        .collect();

    Ok(inertia::render(
        "Vault",
        props! {
            providers => providers,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveVaultProvider>,
) -> laravel::Result<Redirect> {
    let name = form.name.as_str();
    let provider_type = form
        .provider_type
        .as_deref()
        .unwrap_or("HASHICORP")
        .to_ascii_uppercase();
    let (config_json, config_secret) = vault::take_secret(&provider_type, form.config_json.as_deref());
    let raw_token = form.auth_token.clone().or(config_secret).unwrap_or_default();

    create!(VaultProvider {
        user_id: user.id,
        name: name,
        provider_type: &provider_type,
        api_url: form.api_url.as_deref(),
        auth_token: &raw_token,
        namespace: form.namespace.as_deref(),
        config_json: config_json.as_deref(),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "vault_provider.created",
        "settings",
        "vault_provider",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Vault provider added successfully."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut vault_provider: VaultProvider,
    Valid(form): Valid<UpdateVaultProvider>,
) -> laravel::Result<Redirect> {
    user.authorize(VaultProviderPolicy::update, &vault_provider).await?;

    let name = form
        .name
        .present()
        .cloned()
        .unwrap_or_else(|| vault_provider.name.clone());
    let api_url = match form.api_url.present() {
        Some(sent) => sent.clone(),
        None => vault_provider.api_url.clone(),
    };
    let namespace = match form.namespace.present() {
        Some(sent) => sent.clone(),
        None => vault_provider.namespace.clone(),
    };
    let config_json = match form.config_json.present() {
        Some(sent) => sent.clone(),
        None => vault_provider.config_json.clone(),
    };
    let provider_type = form
        .provider_type
        .as_deref()
        .unwrap_or(&vault_provider.provider_type)
        .to_ascii_uppercase();
    let (config_json, config_secret) = vault::take_secret(&provider_type, config_json.as_deref());
    let auth_token = form
        .auth_token
        .clone()
        .or(config_secret)
        .unwrap_or_else(|| vault_provider.auth_token.to_string());

    update!(vault_provider {
        name: &name,
        provider_type: &provider_type,
        api_url: api_url.as_deref(),
        auth_token: &auth_token,
        namespace: namespace.as_deref(),
        config_json: config_json.as_deref(),
        last_test_status: None::<String>,
        last_tested_at: None::<laravel::time::Timestamp>,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "vault_provider.updated",
        "settings",
        "vault_provider",
        Some(&vault_provider.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Vault provider updated."))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    vault_provider: VaultProvider,
) -> laravel::Result<Redirect> {
    user.authorize(VaultProviderPolicy::delete, &vault_provider).await?;
    let name = vault_provider.name.clone();
    vault_provider.delete().await?;

    AuditRecorded::emit(
        &user,
        "vault_provider.deleted",
        "settings",
        "vault_provider",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Vault provider deleted."))
}

pub async fn test_raw(
    Authenticated(_user): Authenticated<User>,
    Valid(form): Valid<TestVaultInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let outcome = vault::test_connection(&vault::Connection {
        provider_type: form.provider_type.as_deref().unwrap_or("HASHICORP"),
        api_url: form.api_url.as_deref(),
        auth_token: form.auth_token.as_deref().unwrap_or(""),
        namespace: form.namespace.as_deref(),
        config_json: form.config_json.as_deref(),
    })
    .await;

    Ok(Json(outcome.into()))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut vault_provider: VaultProvider,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(VaultProviderPolicy::update, &vault_provider).await?;

    let outcome = vault::test_connection(&vault::Connection {
        provider_type: &vault_provider.provider_type,
        api_url: vault_provider.api_url.as_deref(),
        auth_token: &vault_provider.auth_token,
        namespace: vault_provider.namespace.as_deref(),
        config_json: vault_provider.config_json.as_deref(),
    })
    .await;
    let result = ConnectionTest::from(outcome);
    update!(vault_provider {
        last_test_status: Some(result.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(result))
}
