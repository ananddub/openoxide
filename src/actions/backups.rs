use laravel::db;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::prelude::*;
use platform::utils::backup::database::ENCRYPTED_SUFFIX;
use platform::utils::backup::retention::{self, StoredObject};

use crate::http::dto::errors::ApiError;
use crate::jobs::{BackupOperation, RunPanelBackup, RunServiceBackup};
use crate::models::{
    Destination, PanelBackup, Project, ScheduleStatus, Server, Service, ServiceBackup, ServiceBackupRun, ServiceKind,
};
use crate::services::deploy::{DatabaseDump, data_dir};
use crate::services::log_files::{self, LogKind};
use crate::services::server_executor::ServerExecutor;

const LISTED_OBJECTS: usize = 500;

/// Where a backup runs and where it is stored, both owned by the service's owner.
/// A restore may read from another destination than the rule's. Backups never run on the panel host.
pub async fn target(
    backup: &ServiceBackup,
    destination_id: Option<u64>,
) -> laravel::Result<Result<(Server, Destination), &'static str>> {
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
    let destination = match destination_id.or(backup.destination_id) {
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

/// The logical dump that stands for `volume` under this rule: a compose database, or a database
/// service's data directory. `None` means the volume itself is archived.
pub fn logical_dump(service: &Service, backup: &ServiceBackup, volume: &str) -> Option<Result<DatabaseDump, String>> {
    if let Some(compose_service) = &backup.compose_service {
        let password = backup.db_password_encrypted.as_ref().map(|password| password.as_str());
        return Some(DatabaseDump::compose(
            service,
            compose_service,
            backup.db_type.as_deref().unwrap_or_default(),
            backup.database_name.as_deref(),
            backup.db_user.as_deref(),
            password.unwrap_or_default(),
        ));
    }
    (service.kind == ServiceKind::Database && volume == data_dir(service.id))
        .then(|| DatabaseDump::of(service).map(|dump| dump.with_database(backup.database_name.as_deref())))
}

/// What a restore reads and where it loads it. Anything left out comes from the rule.
#[derive(Debug, Default)]
pub struct RestoreSource {
    pub destination_id: Option<u64>,
    pub object_key: Option<String>,
    pub volume_name: Option<String>,
    pub database_name: Option<String>,
}

/// What a queued run will work on, recorded as its history entry.
struct Plan {
    operation: BackupOperation,
    destination_id: Option<u64>,
    object_key: Option<String>,
    volume_name: Option<String>,
    database_name: Option<String>,
}

fn unprocessable(code: &'static str, message: impl Into<String>) -> laravel::Error {
    ApiError::response(StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// Queues a backup of what the rule says, answering 409 while a run is queued or running.
pub async fn queue_backup(backup_id: u64) -> laravel::Result<()> {
    let backup = ServiceBackup::query().find_or_fail(backup_id).await?;
    if let Err(reason) = target(&backup, None).await? {
        return Err(unprocessable("backup_target_missing", reason));
    }
    let service = Service::query().find_or_fail(backup.service_id).await?;
    let database_name = logical_dump(&service, &backup, &backup.volume_name)
        .and_then(Result::ok)
        .and_then(|dump| dump.database().map(str::to_string));
    let plan = Plan {
        operation: BackupOperation::Backup,
        destination_id: backup.destination_id,
        object_key: None,
        volume_name: backup.compose_service.is_none().then(|| backup.volume_name.clone()),
        database_name,
    };

    claim(backup.id, plan).await
}

/// Queues a restore of the chosen object, after checking it can be loaded where it is asked to go.
pub async fn queue_restore(backup_id: u64, source: RestoreSource) -> laravel::Result<()> {
    let backup = ServiceBackup::query().find_or_fail(backup_id).await?;
    let destination_id = source.destination_id.or(backup.destination_id);
    let destination = match target(&backup, destination_id).await? {
        Ok((_, destination)) => destination,
        Err(reason) => return Err(unprocessable("backup_target_missing", reason)),
    };
    let Some(object_key) = source.object_key.or_else(|| backup.last_object_key.clone()) else {
        return Err(unprocessable(
            "backup_missing",
            "There is no successful backup to restore.",
        ));
    };
    destination
        .readable(&object_key)
        .map_err(|reason| unprocessable("backup_unreadable", reason))?;
    // What the object holds, whether or not it is stored encrypted.
    let contents = object_key.strip_suffix(ENCRYPTED_SUFFIX).unwrap_or(&object_key);
    let service = Service::query().find_or_fail(backup.service_id).await?;
    let volume = source.volume_name.unwrap_or_else(|| backup.volume_name.clone());
    let database = source.database_name.filter(|name| !name.is_empty());

    // A `.tar` is a copy of files; anything else is a dump to load into the running database.
    let dump = match logical_dump(&service, &backup, &volume) {
        Some(dump) if backup.compose_service.is_some() || !contents.ends_with(".tar") => {
            Some(dump.map_err(|reason| unprocessable("database_unsupported", reason))?)
        }
        _ => None,
    };
    let mut database_name = None;
    match &dump {
        Some(dump) => {
            let extension = dump.dumper.file_extension();
            if !contents.ends_with(&format!(".{extension}")) {
                return Err(unprocessable(
                    "backup_incompatible",
                    format!("This database restores `.{extension}` objects."),
                ));
            }
            if let Some(name) = &database {
                let taken_from = ServiceBackupRun::query()
                    .filter(
                        ServiceBackupRun::service_backup_id.eq(backup.id)
                            & ServiceBackupRun::operation.eq(BackupOperation::Backup)
                            & ServiceBackupRun::object_key.eq(object_key.as_str()),
                    )
                    .first()
                    .await?
                    .and_then(|run| run.database_name);
                let original = taken_from.as_deref().or(dump.database());
                if dump.database().is_none() {
                    return Err(unprocessable(
                        "database_unsupported",
                        "This database engine has no database to choose.",
                    ));
                }
                if dump.restores_only_into_source() && original != Some(name.as_str()) {
                    return Err(unprocessable(
                        "database_unsupported",
                        "MariaDB and MongoDB backups can only be restored into the database they were taken from.",
                    ));
                }
            }
            database_name = database.or_else(|| dump.database().map(str::to_string));
        }
        None => {
            if !contents.ends_with(".tar") {
                return Err(unprocessable(
                    "backup_incompatible",
                    "A volume can only be restored from a `.tar` backup.",
                ));
            }
            if database.is_some() {
                return Err(unprocessable(
                    "database_unsupported",
                    "A volume restore has no database to choose.",
                ));
            }
            volume_source(service.id, &volume).map_err(|reason| unprocessable("invalid_volume", reason))?;
        }
    }

    let plan = Plan {
        operation: BackupOperation::Restore,
        destination_id,
        object_key: Some(object_key),
        volume_name: backup.compose_service.is_none().then_some(volume),
        database_name,
    };

    claim(backup.id, plan).await
}

/// A Docker volume name, or the service's own database directory. Any other host path is refused.
pub fn volume_source(service_id: u64, name: &str) -> Result<platform::utils::backup::volume::VolumeSource, String> {
    use platform::utils::backup::volume::VolumeSource;

    if name == data_dir(service_id) {
        return Ok(VolumeSource::Directory(name.to_string()));
    }
    // Docker's volume name rules. Anything else could be read as a host path or a mount option.
    let is_volume_name = name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    if !is_volume_name {
        return Err(format!("Invalid Docker volume name: {name}"));
    }
    Ok(VolumeSource::Volume(name.to_string()))
}

async fn claim(backup_id: u64, plan: Plan) -> laravel::Result<()> {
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

        let lost = ServiceBackupRun::query()
            .filter(
                ServiceBackupRun::service_backup_id.eq(backup_id)
                    & ServiceBackupRun::status.is_in(ScheduleStatus::ACTIVE),
            )
            .get()
            .await?;
        for run in lost {
            let log_path = LogKind::BackupRun.path(run.id);
            log_files::write(&log_path, "The run was lost before it finished.").await?;
            update!(ServiceBackupRun::query().filter(ServiceBackupRun::id.eq(run.id)) {
                status: ScheduleStatus::Failed,
                log_path: Some(log_path.as_str()),
                finished_at: Some(laravel::now()),
                updated_at: laravel::now(),
            })
            .await?;
        }
        create!(ServiceBackupRun {
            service_backup_id: backup_id,
            run_id: run_id.as_str(),
            operation: plan.operation,
            status: ScheduleStatus::Queued,
            destination_id: plan.destination_id,
            object_key: plan.object_key.as_deref(),
            volume_name: plan.volume_name.as_deref(),
            database_name: plan.database_name.as_deref(),
        })
        .await?;

        RunServiceBackup {
            backup_id,
            run_id,
            operation: plan.operation,
        }
        .dispatch()
        .await?;

        Ok(())
    })
    .await
}

/// The newest objects under `folder` of a destination, listed from the service's server, which is
/// where a restore downloads them. This is how backups are found again on a fresh install.
pub async fn stored_objects(
    backup: &ServiceBackup,
    destination_id: Option<u64>,
    folder: &str,
) -> laravel::Result<Vec<StoredObject>> {
    let (server, destination) = target(backup, destination_id)
        .await?
        .map_err(|reason| unprocessable("backup_target_missing", reason))?;
    let failed = |reason: String| unprocessable("listing_failed", destination.redact(reason));
    let executor = ServerExecutor::new(&server)
        .map_err(failed)?
        .command_executor()
        .await
        .map_err(failed)?;
    let mut objects = retention::list_recursive(&executor, &destination.s3(), folder.trim_matches('/'))
        .await
        .map_err(|error| failed(format!("Could not list the bucket: {error}")))?;
    objects.sort_unstable_by(|a, b| b.modified.cmp(&a.modified));
    objects.truncate(LISTED_OBJECTS);

    Ok(objects)
}

/// Queues a backup of the panel itself, answering 409 while one is queued or running.
pub async fn queue_panel(backup_id: u64) -> laravel::Result<()> {
    db::transaction_with_attempts(3, async |_| {
        let stale = laravel::now() - 35.minutes();
        let claimable = PanelBackup::last_status.is_null()
            | PanelBackup::last_status.is_in([ScheduleStatus::Succeeded, ScheduleStatus::Failed])
            | PanelBackup::updated_at.lt(stale);
        let run_id = laravel::str::random(32);
        let claimed = update!(PanelBackup::query().filter(PanelBackup::id.eq(backup_id)).filter(claimable) {
            last_status: Some(ScheduleStatus::Queued),
            run_id: Some(run_id.as_str()),
            updated_at: laravel::now(),
        })
        .await?;
        if claimed == 0 {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "backup_run_in_progress",
                "A panel backup is already in progress.",
            ));
        }

        RunPanelBackup { backup_id, run_id }.dispatch().await?;

        Ok(())
    })
    .await
}
