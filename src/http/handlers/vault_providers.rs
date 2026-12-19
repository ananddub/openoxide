use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::vault::{SaveVaultProvider, TestVaultInput, UpdateVaultProvider};
use crate::models::{User, VaultProvider, VaultProviderPolicy, Workspace};
use crate::services::vault;

async fn used_by(user: &User, provider: &VaultProvider) -> laravel::Result<Option<String>> {
    let usage = vault::provider_usage(user.id).await?;
    Ok(usage.get(&provider.id).map(|labels| labels.join(", ")))
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let providers = VaultProvider::query()
        .filter(crate::in_workspace!(VaultProvider, scope))
        .order_by(VaultProvider::id.desc())
        .get()
        .await?;
    let usage = vault::provider_usage(user.id).await?;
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
            usage => usage,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveVaultProvider>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let name = form.name.as_str();
    let provider_type = form
        .provider_type
        .as_deref()
        .unwrap_or("HASHICORP")
        .to_ascii_uppercase();
    if !vault::PROVIDER_TYPES.contains(&provider_type.as_str()) {
        invalid!(provider_type => "Choose a supported provider type.");
    }
    if !vault::is_provider_name(name) {
        invalid!(name => vault::PROVIDER_NAME_MESSAGE);
    }
    let (config_json, config_secret) = vault::take_secret(&provider_type, form.config_json.as_deref());
    let raw_token = form.auth_token.clone().or(config_secret).unwrap_or_default();

    create!(VaultProvider {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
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
    if name != vault_provider.name
        && let Some(used_by) = used_by(&user, &vault_provider).await?
    {
        invalid!(name => format!("Rename blocked: variables still reference \"{}\" in {used_by}.", vault_provider.name));
    }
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
    // Another vendor must never be sent the stored credential, so the type is fixed.
    if form
        .provider_type
        .as_deref()
        .is_some_and(|sent| !sent.eq_ignore_ascii_case(&vault_provider.provider_type))
    {
        invalid!(provider_type => "The provider type cannot be changed. Create a new provider instead.");
    }
    let provider_type = vault_provider.provider_type.clone();
    // Only a new name is checked, so a provider saved before this rule can still be edited.
    if name != vault_provider.name && !vault::is_provider_name(&name) {
        invalid!(name => vault::PROVIDER_NAME_MESSAGE);
    }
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
    if let Some(used_by) = used_by(&user, &vault_provider).await? {
        let message = format!("Delete failed: variables still reference this provider in {used_by}.");
        return Ok(redirect!(index).with("status", message));
    }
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
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<TestVaultInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let provider_type = form.provider_type.as_deref().unwrap_or("HASHICORP");
    let mut auth_token = form.auth_token.clone().unwrap_or_default();
    // Editing leaves the token blank to keep it, so test with the one already stored.
    if auth_token.trim().is_empty()
        && let Some(id) = form.id
    {
        let saved = VaultProvider::query().find_or_fail(id).await?;
        user.authorize(VaultProviderPolicy::update, &saved).await?;
        // Another vendor must never be sent this credential.
        if saved.provider_type.eq_ignore_ascii_case(provider_type) {
            auth_token = saved.auth_token.to_string();
        }
    }
    let outcome = vault::test_connection(&vault::Connection {
        provider_type,
        api_url: form.api_url.as_deref(),
        auth_token: &auth_token,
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
