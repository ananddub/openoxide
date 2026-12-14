use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use laravel::validation::invalid;
use platform::utils::backup::retention;
use serde::Serialize;

use crate::actions;
use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::services::RestoreServiceBackup;
use crate::http::handlers::projects::services as service_handlers;
use crate::jobs::service_backup::{redact, restore_directories, s3_destination};
use crate::models::{Service, ServiceBackup, ServicePolicy, User};
use crate::services::server_executor::ServerExecutor;

const LIST_LIMIT: Duration = Duration::from_secs(30);

#[derive(Serialize)]
pub struct RestorePoint {
    key: String,
    size: u64,
    modified: String,
}

/// Whether `key` names a file directly inside one of the rule's own folders.
fn is_restore_point(backup: &ServiceBackup, key: &str) -> bool {
    key.rsplit_once('/').is_some_and(|(directory, name)| {
        !name.starts_with('.')
            && (name.ends_with(".tar") || name.ends_with(".gz"))
            && restore_directories(backup).iter().any(|own| own == directory)
    })
}

/// The objects a restore can read, newest first.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    backup: ServiceBackup,
) -> laravel::Result<Json<Vec<RestorePoint>>> {
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(backup.service_id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;

    let unprocessable = |code, message: String| ApiError::response(StatusCode::UNPROCESSABLE_ENTITY, code, &message);
    let (server, destination) = actions::backups::target(&backup)
        .await?
        .map_err(|reason| unprocessable("backup_target_missing", reason.to_string()))?;
    let listed = async {
        let executor = ServerExecutor::new(&server)?.command_executor().await?;
        let s3 = s3_destination(&destination);
        let mut points = Vec::new();
        for directory in restore_directories(&backup) {
            let files = retention::list(&executor, &s3, &directory)
                .await
                .map_err(|e| format!("Could not list backups: {e}"))?;
            points.extend(files.into_iter().map(|file| RestorePoint {
                key: format!("{directory}/{}", file.name),
                size: file.size,
                modified: file.modified,
            }));
        }
        points.retain(|point| is_restore_point(&backup, &point.key));
        points.sort_unstable_by(|a, b| b.modified.cmp(&a.modified));
        Ok::<_, String>(points)
    };
    let points = tokio::time::timeout(LIST_LIMIT, listed)
        .await
        .unwrap_or_else(|_| Err("Listing the backups took too long.".to_string()))
        .map_err(|error| unprocessable("backup_listing_failed", redact(error, &destination)))?;

    Ok(Json(points))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    backup: ServiceBackup,
    Valid(form): Valid<RestoreServiceBackup>,
) -> laravel::Result<Redirect> {
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(backup.service_id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;

    if let Some(key) = &form.object_key
        && !is_restore_point(&backup, key)
    {
        invalid!(object_key => "Choose one of this rule's backups.");
    }
    actions::backups::queue_restore(backup.id, form.object_key.clone()).await?;

    AuditRecorded::emit(
        &user,
        "service.backup_restored",
        "deployments",
        "service_backup",
        Some(&backup.name),
        None,
    )
    .await;

    Ok(redirect!(service_handlers::show, &service).with("status", "Restore queued."))
}
