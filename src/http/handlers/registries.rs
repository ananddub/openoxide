use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::registries::{StoreRegistry, TestRegistryInput, UpdateRegistry};
use crate::models::{Registry, RegistryPolicy, Server, Service, User, Workspace};
use crate::services::deploy::RegistryLogin;
use crate::services::{local_server, registry};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    local_server::ensure(&user).await?;

    let (registries, servers) = tokio::try_join!(
        Registry::query()
            .filter(crate::in_workspace!(Registry, scope))
            .order_by(Registry::id.desc())
            .get(),
        Server::query()
            .filter(crate::in_workspace!(Server, scope))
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
    let workspace = Workspace::active(&user).await?;
    Server::ensure_owned(user.id, form.server_id).await?;

    let name = form.name.as_str();
    create!(Registry {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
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
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<TestRegistryInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    Server::ensure_owned(user.id, form.server_id).await?;
    let password = match form.password.filter(|password| !password.trim().is_empty()) {
        Some(sent) => sent,
        None => match form.id {
            Some(id) => Registry::query()
                .filter(Registry::id.eq(id) & crate::in_workspace!(Registry, scope))
                .first_or_fail()
                .await?
                .password
                .to_string(),
            None => invalid!(password => "The password is required."),
        },
    };

    let outcome = check(
        user.id,
        form.server_id,
        &form.registry_url,
        &form.username,
        password.trim(),
    )
    .await?;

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
        check(
            user.id,
            registry.server_id,
            &registry.registry_url,
            &registry.username,
            &password,
        )
        .await?
        .into()
    };
    update!(registry {
        last_test_status: Some(result.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(result))
}

/// Tests from the registry's server when it names one, otherwise from the panel.
async fn check(
    user_id: u64,
    server_id: Option<u64>,
    registry_url: &str,
    username: &str,
    password: &str,
) -> laravel::Result<Result<String, String>> {
    let Some(server_id) = server_id else {
        return Ok(registry::probe_registry(registry_url, username, password).await);
    };
    let server = Server::query()
        .filter(Server::id.eq(server_id) & Server::user_id.eq(user_id))
        .first()
        .await?;
    let Some(server) = server else {
        return Ok(Err(
            "The registry's server no longer exists. Edit the registry to choose another.".to_string(),
        ));
    };
    let login = RegistryLogin::new(registry_url, username, password);
    Ok(registry::sign_in_from(&server, &login).await)
}
