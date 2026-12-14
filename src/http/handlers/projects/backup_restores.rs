use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions;
use crate::actions::backups::RestoreSource;
use crate::events::AuditRecorded;
use crate::http::dto::services::RestoreServiceBackup;
use crate::http::handlers::projects::services as service_handlers;
use crate::models::{Destination, DestinationPolicy, Service, ServiceBackup, ServicePolicy, User};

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

    if let Some(destination_id) = form.destination_id {
        let destination = Destination::query().find_or_fail(destination_id).await?;
        user.authorize(DestinationPolicy::view, &destination).await?;
    }
    let source = RestoreSource {
        destination_id: form.destination_id,
        object_key: form.object_key.filter(|key| !key.is_empty()),
        volume_name: form.volume_name.filter(|volume| !volume.is_empty()),
        database_name: form.database_name,
    };

    actions::backups::queue_restore(backup.id, source).await?;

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
