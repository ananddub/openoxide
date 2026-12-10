use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::registries::{StoreRegistry, TestRegistryInput, UpdateRegistry};
use crate::models::{Registry, RegistryPolicy, Server, Service, User};
use crate::services::{local_server, registry};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    local_server::ensure(&user).await?;

    let (registries, servers) = tokio::try_join!(
        Registry::query()
            .filter(Registry::user_id.eq(user.id))
            .order_by(Registry::id.desc())
            .get(),
        Server::query()
            .filter(Server::user_id.eq(user.id))
            .order_by(Server::name.asc())
            .get(),
    )?;

    Ok(inertia::render(
        "Registry",
        props! {
            registries => registries,
            servers => servers,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreRegistry>,
) -> laravel::Result<Redirect> {
    Server::ensure_owned(user.id, form.server_id).await?;

    let name = form.name.as_str();
    create!(Registry {
        user_id: user.id,
        server_id: form.server_id,
        name: name,
        registry_url: &form.registry_url,
        username: &form.username,
        password: form.password.trim(),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "registry.created",
        "infrastructure",
        "registry",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Registry added successfully."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut registry: Registry,
    Valid(form): Valid<UpdateRegistry>,
) -> laravel::Result<Redirect> {
    user.authorize(RegistryPolicy::update, &registry).await?;
    let server_id = match form.server_id.present() {
        Some(sent) => {
            Server::ensure_owned(user.id, *sent).await?;
            *sent
        }
        None => registry.server_id,
    };
    let name = form.name.present().cloned().unwrap_or_else(|| registry.name.clone());
    let registry_url = form
        .registry_url
        .present()
        .cloned()
        .unwrap_or_else(|| registry.registry_url.clone());
    let username = form
        .username
        .present()
        .cloned()
        .unwrap_or_else(|| registry.username.clone());
    let password = form
        .password
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| registry.password.to_string());

    update!(registry {
        server_id: server_id,
        name: &name,
        registry_url: &registry_url,
        username: &username,
        password: &password,
        last_test_status: None::<String>,
        last_tested_at: None::<laravel::time::Timestamp>,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "registry.updated",
        "infrastructure",
        "registry",
        Some(&registry.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Registry updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, registry: Registry) -> laravel::Result<Redirect> {
    user.authorize(RegistryPolicy::delete, &registry).await?;
    let services = Service::query()
        .filter(Service::registry_id.eq(Some(registry.id)))
        .count()
        .await?;
    if services > 0 {
        let message = format!("Delete failed: {services} service(s) pull from this registry.");
        return Ok(redirect!(index).with("status", message));
    }
    let name = registry.name.clone();
    registry.delete().await?;

    AuditRecorded::emit(
        &user,
        "registry.deleted",
        "infrastructure",
        "registry",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Registry deleted."))
}

pub async fn test_raw(
    Authenticated(_user): Authenticated<User>,
    Valid(form): Valid<TestRegistryInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let outcome = registry::probe_registry(&form.registry_url, &form.username, &form.password).await;

    Ok(Json(outcome.into()))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut registry: Registry,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(RegistryPolicy::update, &registry).await?;

    let password = registry.password.to_string();
    let result = if password.is_empty() {
        ConnectionTest::failed("Stored password is empty. Edit the registry to re-save it.")
    } else {
        registry::probe_registry(&registry.registry_url, &registry.username, &password)
            .await
            .into()
    };
    update!(registry {
        last_test_status: Some(result.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(result))
}
