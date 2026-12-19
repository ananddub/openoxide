use std::collections::HashMap;

use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions;
use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::dns::{SaveDnsProvider, TestDnsInput, TestSavedDnsInput, UpdateDnsProvider};
use crate::models::{DnsProvider, DnsProviderPolicy, DnsZone, User, Workspace};
use crate::services::dns::Dns;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let providers = DnsProvider::query()
        .filter(crate::in_workspace!(DnsProvider, scope))
        .with_count(DnsProvider::zones)
        .order_by(DnsProvider::id.desc())
        .get()
        .await?;

    let public_configs: HashMap<u64, dns::Credentials> = providers
        .iter()
        .map(|provider| (provider.id, public_config(provider)))
        .collect();

    Ok(inertia::render(
        "DnsProviders",
        props! {
            providers => providers,
            public_configs => public_configs,
        },
    ))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    mut dns_provider: DnsProvider,
    gateway: Inject<Dns>,
) -> laravel::Result<Page> {
    user.authorize(DnsProviderPolicy::view, &dns_provider).await?;

    // The first visit fills the cache...
    let cached = DnsZone::query()
        .filter(DnsZone::dns_provider_id.eq(dns_provider.id))
        .first()
        .await?;
    let mut sync_error = None;
    if cached.is_none() {
        sync_error = match gateway.client(&dns_provider) {
            Ok(client) => actions::dns::sync_zones(&mut dns_provider, client.as_ref())
                .await?
                .err(),
            Err(error) => Some(error.to_string()),
        };
    }

    let zones = DnsZone::query()
        .filter(DnsZone::dns_provider_id.eq(dns_provider.id))
        .with_count(DnsZone::records)
        .order_by(DnsZone::name.asc())
        .get()
        .await?;

    Ok(inertia::render(
        "DnsZones",
        props! {
            provider => dns_provider,
            zones => zones,
            sync_error => sync_error,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveDnsProvider>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let Some(kind) = dns::Kind::parse(&form.provider_type) else {
        invalid!(provider_type => "Choose a supported DNS provider.");
    };
    let credentials = credentials(&form.config_json);
    if let Err(error) = dns::connect(kind, credentials.clone(), None) {
        invalid!(config_json => error.to_string());
    }

    create!(DnsProvider {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        name: &form.name,
        provider_type: kind.id(),
        config: &serde_json::to_string(&credentials)?,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "dns_provider.created",
        "infrastructure",
        "dns_provider",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "DNS provider added."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut dns_provider: DnsProvider,
    Valid(form): Valid<UpdateDnsProvider>,
) -> laravel::Result<Redirect> {
    user.authorize(DnsProviderPolicy::update, &dns_provider).await?;

    let name = form
        .name
        .present()
        .cloned()
        .unwrap_or_else(|| dns_provider.name.clone());
    let replaced = credentials(form.config_json.as_deref().unwrap_or("{}"));

    if !replaced.is_empty() {
        let mut merged = credentials(&dns_provider.config);
        merged.extend(replaced);
        if let Some(kind) = dns::Kind::parse(&dns_provider.provider_type)
            && let Err(error) = dns::connect(kind, merged.clone(), None)
        {
            invalid!(config_json => error.to_string());
        }
        update!(dns_provider {
            config: &serde_json::to_string(&merged)?,
            last_test_status: None::<String>,
            last_tested_at: None::<laravel::time::Timestamp>,
        })
        .await?;
    }
    update!(dns_provider { name: &name }).await?;

    AuditRecorded::emit(
        &user,
        "dns_provider.updated",
        "infrastructure",
        "dns_provider",
        Some(&dns_provider.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "DNS provider updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, dns_provider: DnsProvider) -> laravel::Result<Redirect> {
    user.authorize(DnsProviderPolicy::delete, &dns_provider).await?;
    let name = dns_provider.name.clone();
    dns_provider.delete().await?;

    AuditRecorded::emit(
        &user,
        "dns_provider.deleted",
        "infrastructure",
        "dns_provider",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "DNS provider deleted."))
}

pub async fn test_raw(
    Authenticated(_user): Authenticated<User>,
    gateway: Inject<Dns>,
    Valid(form): Valid<TestDnsInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    if dns::Kind::parse(&form.provider_type).is_none() {
        invalid!(provider_type => "Choose a supported DNS provider.");
    }

    let client = gateway.connect(&form.provider_type, credentials(&form.config_json));
    Ok(Json(probe(client).await))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut dns_provider: DnsProvider,
    gateway: Inject<Dns>,
    Valid(form): Valid<TestSavedDnsInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(DnsProviderPolicy::update, &dns_provider).await?;

    let typed = credentials(form.config_json.as_deref().unwrap_or("{}"));
    if !typed.is_empty() {
        let mut merged = credentials(&dns_provider.config);
        merged.extend(typed);
        return Ok(Json(probe(gateway.connect(&dns_provider.provider_type, merged)).await));
    }

    let response = probe(gateway.client(&dns_provider)).await;
    update!(dns_provider {
        last_test_status: Some(response.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(response))
}

async fn probe(client: dns::Result<Box<dyn dns::Provider>>) -> ConnectionTest {
    let result = match client {
        Ok(client) => client.test_connection().await,
        Err(error) => Err(error),
    };
    result
        .map(|()| "Connection verified.".to_string())
        .map_err(|error| error.to_string())
        .into()
}

fn public_config(provider: &DnsProvider) -> dns::Credentials {
    let mut stored = credentials(&provider.config);
    let visible = dns::Kind::parse(&provider.provider_type).map_or(&[][..], dns::Kind::public_fields);
    stored.retain(|field, _| visible.contains(&field.as_str()));
    stored
}

/// The non-empty fields of a submitted credentials object.
fn credentials(json: &str) -> dns::Credentials {
    let mut credentials: dns::Credentials = serde_json::from_str(json).unwrap_or_default();
    credentials.retain(|_, value| !value.trim().is_empty());
    credentials
}
