use laravel::db;
use laravel::http::StatusCode;
use laravel::model::update;
use laravel::prelude::*;

use crate::http::dto::errors::ApiError;
use crate::jobs::{BackupOperation, RunServiceBackup};
use crate::models::{Destination, Project, ScheduleStatus, Server, Service, ServiceBackup};

/// Where a backup runs and where it is stored, both owned by the service's owner.
/// Backups never run on the panel host.
pub async fn target(backup: &ServiceBackup) -> laravel::Result<Result<(Server, Destination), &'static str>> {
    let service = Service::query().find_or_fail(backup.service_id).await?;
    let project = Project::query().find_or_fail(service.project_id).await?;

    let server = match service.server_id {
        Some(id) => {
            Server::query()
                .filter(Server::id.eq(id) & Server::user_id.eq(project.user_id))
                .first()
                .await?
        }
        None => None,
    };
    let Some(server) = server else {
        return Ok(Err("The service has no server to run the backup on."));
    };
    let destination = match backup.destination_id {
        Some(id) => {
            Destination::query()
                .filter(Destination::id.eq(id) & Destination::user_id.eq(project.user_id))
                .first()
                .await?
        }
        None => None,
    };
    let Some(destination) = destination else {
        return Ok(Err("The backup has no S3 destination."));
    };

    Ok(Ok((server, destination)))
}

/// Queues a backup or restore, answering 409 while one is queued or running.
pub async fn queue(backup_id: u64, operation: BackupOperation) -> laravel::Result<()> {
    dispatch(backup_id, operation, None).await
}

/// Queues a restore of `object_key`, or of the last backup.
pub async fn queue_restore(backup_id: u64, object_key: Option<String>) -> laravel::Result<()> {
    dispatch(backup_id, BackupOperation::Restore, object_key).await
}

async fn dispatch(backup_id: u64, operation: BackupOperation, restore_key: Option<String>) -> laravel::Result<()> {
    let backup = ServiceBackup::query().find_or_fail(backup_id).await?;
    let unprocessable = |code, message| ApiError::response(StatusCode::UNPROCESSABLE_ENTITY, code, message);
    if let Err(reason) = target(&backup).await? {
        return Err(unprocessable("backup_target_missing", reason));
    }
    if operation == BackupOperation::Restore && backup.last_object_key.is_none() && restore_key.is_none() {
        return Err(unprocessable(
            "backup_missing",
            "There is no successful backup to restore.",
        ));
    }

    db::transaction_with_attempts(3, async |_| {
        // Past the job's timeout an "active" run was lost with its worker and must not block forever...
        let stale = laravel::now() - 35.minutes();
        let claimable = ServiceBackup::last_status.is_null()
            | ServiceBackup::last_status.is_in([ScheduleStatus::Succeeded, ScheduleStatus::Failed])
            | ServiceBackup::updated_at.lt(stale);
        let run_id = laravel::str::random(32);
        let claimed = update!(ServiceBackup::query().filter(ServiceBackup::id.eq(backup_id)).filter(claimable) {
            last_status: Some(ScheduleStatus::Queued),
            run_id: Some(run_id.as_str()),
            updated_at: laravel::now(),
        })
        .await?;
        if claimed == 0 {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "backup_run_in_progress",
                "A backup or restore is already in progress.",
            ));
        }

        RunServiceBackup {
            backup_id,
            run_id,
            operation,
            restore_key: restore_key.clone(),
        }
        .dispatch()
        .await?;

        Ok(())
    })
    .await
}
