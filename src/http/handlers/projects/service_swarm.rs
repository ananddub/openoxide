//! A service's Swarm settings: read all of them, replace all of them (the YAML/JSON editor), or
//! replace one section (the per-section forms).

use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::{Map, Value, json};

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::swarm_settings::{SECTIONS, SwarmSettingsView};
use crate::models::{Service, ServiceKind, ServicePolicy, User};
use crate::services::deploy::options::legacy_resources;
use crate::services::deploy::swarm::{Context, SettingsError, SwarmSettings};

fn not_on_swarm() -> laravel::Error {
    ApiError::response(
        StatusCode::CONFLICT,
        "not_swarm",
        "This service runs standalone. Choose Swarm as its deploy mode first.",
    )
}

/// Validation problems keyed by field path, the shape the settings sheet shows on each input.
fn rejected(errors: Vec<SettingsError>) -> laravel::Error {
    let mut fields: Map<String, Value> = Map::new();
    for error in &errors {
        fields
            .entry(error.field.clone())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .expect("an array")
            .push(json!(error.message));
    }
    let message = errors.first().map_or_else(String::new, ToString::to_string);
    ApiError::fields(message, Value::Object(fields))
}

fn malformed(message: String) -> laravel::Error {
    ApiError::fields(message.clone(), json!({ "settings": [message] }))
}

fn context(service: &Service) -> Context {
    Context {
        is_database: service.kind == ServiceKind::Database,
        reserved_ports: Vec::new(),
    }
}

async fn authorized(user: &User, id: u64, ability: fn(&User, &Service) -> bool) -> laravel::Result<Service> {
    let service = Service::query().with(Service::project).find_or_fail(id).await?;
    user.authorize(ability, &service).await?;
    Ok(service)
}

fn view(service: &Service) -> laravel::Result<SwarmSettingsView> {
    let mut settings = service.swarm().map_err(malformed)?;
    if settings.resources.is_none() {
        settings.resources = legacy_resources(service).map_err(malformed)?;
    }
    let mut notices = Vec::new();
    if service.kind == ServiceKind::Database {
        notices.push("Databases run a single replica pinned to one node.".to_string());
    }
    Ok(SwarmSettingsView {
        deploy_mode: if service.on_swarm() { "swarm" } else { "standalone" }.to_string(),
        settings,
        replicas: service.replicas,
        registry_id: service.swarm_registry_id,
        last_update_state: service.swarm_last_update_state.clone(),
        image_digest: service.swarm_image_digest.clone(),
        notices,
    })
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    service: Service,
) -> laravel::Result<Json<SwarmSettingsView>> {
    let service = authorized(&user, service.id, ServicePolicy::view).await?;
    Ok(Json(view(&service)?))
}

async fn save(
    user: &User,
    mut service: Service,
    settings: SwarmSettings,
    action: &str,
) -> laravel::Result<Json<SwarmSettingsView>> {
    settings.validate(&context(&service)).map_err(rejected)?;
    update!(service {
        swarm_settings: Some(settings.to_json()),
    })
    .await?;
    AuditRecorded::emit(user, action, "deployments", "service", Some(&service.name), None).await;
    Ok(Json(view(&service)?))
}

/// Replaces every section: `{ "settings": { ... } }`.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Json(body): Json<Value>,
) -> laravel::Result<Json<SwarmSettingsView>> {
    let service = authorized(&user, service.id, ServicePolicy::update).await?;
    if !service.on_swarm() {
        return Err(not_on_swarm());
    }
    let settings = body.get("settings").cloned().unwrap_or(Value::Null);
    let settings: SwarmSettings = serde_json::from_value(settings).map_err(|error| malformed(error.to_string()))?;
    save(&user, service, settings, "service.swarm_updated").await
}

/// Replaces one section with the request body; `null` clears it.
pub async fn update_section(
    Authenticated(user): Authenticated<User>,
    service: Service,
    axum::extract::Path((_, section)): axum::extract::Path<(u64, String)>,
    Json(body): Json<Value>,
) -> laravel::Result<Json<SwarmSettingsView>> {
    let service = authorized(&user, service.id, ServicePolicy::update).await?;
    if !service.on_swarm() {
        return Err(not_on_swarm());
    }
    if !SECTIONS.contains(&section.as_str()) {
        return Err(ApiError::not_found());
    }
    let current = service.swarm().map_err(malformed)?;
    let Value::Object(mut sections) = serde_json::to_value(&current).map_err(|error| malformed(error.to_string()))?
    else {
        return Err(malformed("The saved settings are not an object.".into()));
    };
    if body.is_null() {
        sections.remove(&section);
    } else {
        sections.insert(section, body);
    }
    let settings: SwarmSettings =
        serde_json::from_value(Value::Object(sections)).map_err(|error| malformed(error.to_string()))?;
    save(&user, service, settings, "service.swarm_updated").await
}
