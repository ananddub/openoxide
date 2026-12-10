use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions;
use crate::events::AuditRecorded;
use crate::http::handlers::projects::services as service_handlers;
use crate::jobs::BackupOperation;
use crate::models::{Service, ServiceBackup, ServicePolicy, User};

pub async fn store(Authenticated(user): Authenticated<User>, backup: ServiceBackup) -> laravel::Result<Redirect> {
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(backup.service_id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;

    actions::backups::queue(backup.id, BackupOperation::Restore).await?;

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
