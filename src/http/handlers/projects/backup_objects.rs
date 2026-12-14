use laravel::auth::Authenticated;
use laravel::prelude::*;
use serde::Serialize;

use crate::actions;
use crate::http::dto::services::BackupObjectsQuery;
use crate::models::{Destination, DestinationPolicy, Service, ServiceBackup, ServicePolicy, User};

#[derive(Serialize)]
pub struct BackupObject {
    pub key: String,
    pub size: u64,
    pub modified_at: String,
}

#[derive(Serialize)]
pub struct BackupObjects {
    pub objects: Vec<BackupObject>,
}

/// What a destination holds, so a backup taken before a reinstall can still be picked to restore.
pub async fn index(
    Authenticated(user): Authenticated<User>,
    backup: ServiceBackup,
    Query(query): Query<BackupObjectsQuery>,
) -> laravel::Result<Json<BackupObjects>> {
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(backup.service_id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;
    if let Some(destination_id) = query.destination_id {
        let destination = Destination::query().find_or_fail(destination_id).await?;
        user.authorize(DestinationPolicy::view, &destination).await?;
    }

    let folder = query.folder.unwrap_or_default();
    let objects = actions::backups::stored_objects(&backup, query.destination_id, &folder)
        .await?
        .into_iter()
        .map(|object| BackupObject {
            key: object.key,
            size: object.size,
            modified_at: object.modified,
        })
        .collect();

    Ok(Json(BackupObjects { objects }))
}
