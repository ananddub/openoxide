use std::time::Duration;

use laravel::cache;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use os::OsCli;
use os::docker::DockerCli;
use os::docker::query::filter::{ContainerFilter, ContainerStatus};
use os::exec::CommandExecutor;
use platform::utils::backup::database::S3Destination;
use platform::utils::backup::retention;
use platform::utils::backup::volume::{VolumeBackup, VolumeBackupRunner, VolumeServiceTarget, VolumeSource};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::actions::backups::target;
use crate::actions::deployments::operation_lock;
use crate::models::{
    Deployment, DeploymentStatus, Destination, InAppNotification, NotificationLevel, Project, ScheduleStatus, Service,
    ServiceBackup, ServiceKind,
};
use crate::services::deploy::{DatabaseDump, data_dir, is_volume_name};
use crate::services::notifications::{self, NotificationEvent};
use crate::services::server_executor::ServerExecutor;

const MAX_OUTPUT_CHARS: usize = 4000;
/// Shorter than the job timeout, so containers stopped for a transfer are always started again.
const TRANSFER_LIMIT: Duration = Duration::from_secs(25 * 60);
const SWARM_SERVICE_LABEL: &str = "com.docker.swarm.service.name";
const TASK_STOP_CHECKS: u32 = 60;
const TASK_STOP_INTERVAL: Duration = Duration::from_secs(1);

/// What a transfer stopped and has to bring back.
enum Stopped {
    Container(String),
    /// Swarm replaces a stopped task, so its service is scaled to zero instead.
    Service {
        name: String,
        replicas: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackupOperation {
    Backup,
    Restore,
}

/// The object a run used, and anything that went wrong without failing it.
type Outcome = (String, Option<String>);

#[derive(Queueable)]
pub struct RunServiceBackup {
    pub backup_id: u64,
    pub run_id: String,
    pub operation: BackupOperation,
    /// The restore point to read; the last backup when `None`.
    pub restore_key: Option<String>,
}

#[job(timeout = 30.minutes())]
impl RunServiceBackup {
    pub async fn handle(self) -> laravel::Result<()> {
        let claimed = update!(ServiceBackup::query().filter(
            ServiceBackup::id.eq(self.backup_id)
                & ServiceBackup::run_id.eq(self.run_id.as_str())
                & ServiceBackup::last_status.eq(ScheduleStatus::Queued)
        ) {
            last_status: Some(ScheduleStatus::Running),
            updated_at: laravel::now(),
        })
        .await?;
        if claimed == 0 {
            return Ok(());
        }
        let backup = ServiceBackup::query().find_or_fail(self.backup_id).await?;

        let (server, destination) = match target(&backup).await? {
            Ok(target) => target,
            Err(reason) => return self.record(&backup, Err(reason.to_string())).await,
        };
        let service = Service::query().find_or_fail(backup.service_id).await?;
        let dump = (service.kind == ServiceKind::Database && backup.volume_name == data_dir(service.id))
            .then(|| DatabaseDump::of(&service));
        let restore_key = self.restore_key.clone().or_else(|| backup.last_object_key.clone());
        let restoring_dump = restore_key.as_deref().is_some_and(|key| !key.ends_with(".tar"));
        let object_key = match (self.operation, &dump) {
            (BackupOperation::Backup, Some(Ok(dump))) => dump_key(&backup, dump),
            (BackupOperation::Backup, _) => object_key(&backup),
            (BackupOperation::Restore, _) => restore_key.unwrap_or_default(),
        };
        let transferred = async {
            let executor = ServerExecutor::new(&server)?.command_executor().await?;
            let s3 = s3_destination(&destination);
            let keep_latest = usize::try_from(backup.keep_latest).unwrap_or_default();
            // A database directory is copied while stopped; a logical dump is taken from the live
            // container, which is also how old `.tar` backups of a database stay restorable.
            match (self.operation, &dump) {
                (BackupOperation::Backup, Some(Ok(dump))) => {
                    dump_database(&executor, dump, &s3, &object_key, keep_latest).await
                }
                (BackupOperation::Backup, Some(Err(reason))) => Err(reason.clone()),
                (BackupOperation::Restore, Some(Ok(dump))) if restoring_dump => {
                    restore_database(&executor, dump, &s3, &object_key).await.map(|()| None)
                }
                (BackupOperation::Backup, None) => {
                    back_up(
                        &executor,
                        backup.service_id,
                        &backup.volume_name,
                        &s3,
                        &object_key,
                        keep_latest,
                        backup.turn_off,
                    )
                    .await
                }
                (BackupOperation::Restore, _) => transfer(
                    &executor,
                    self.operation,
                    backup.service_id,
                    &backup.volume_name,
                    &s3,
                    &object_key,
                    backup.turn_off,
                )
                .await
                .map(|()| None),
            }
        };
        let logical =
            dump.as_ref().is_some_and(Result::is_ok) && (self.operation == BackupOperation::Backup || restoring_dump);
        let stops_containers = match volume_source(backup.service_id, &backup.volume_name) {
            Ok(VolumeSource::Directory(_)) => !logical,
            Ok(VolumeSource::Volume(_)) => self.operation == BackupOperation::Backup && backup.turn_off,
            Err(_) => false,
        };
        let result = match stops_containers {
            true => without_deployments(backup.service_id, transferred).await?,
            false => transferred.await,
        }
        .map(|warning| (object_key, warning.map(|warning| redact(warning, &destination))))
        .map_err(|error| redact(error, &destination));

        self.record(&backup, result).await
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        let backup = ServiceBackup::query().find_or_fail(self.backup_id).await?;
        self.record(&backup, Err(error.to_string())).await
    }
}

impl RunServiceBackup {
    /// Records the outcome unless a newer run has taken over the backup.
    async fn record(&self, backup: &ServiceBackup, result: Result<Outcome, String>) -> laravel::Result<()> {
        let (status, output, object_key) = match result {
            Ok((key, warning)) => {
                let verb = match self.operation {
                    BackupOperation::Backup => "Backed up to",
                    BackupOperation::Restore => "Restored from",
                };
                let object_key = match self.operation {
                    BackupOperation::Backup => Some(key.clone()),
                    BackupOperation::Restore => backup.last_object_key.clone(),
                };
                let mut output = format!("{verb} {key}");
                if let Some(warning) = warning {
                    output = format!("{output}\n{warning}");
                }
                (ScheduleStatus::Succeeded, output, object_key)
            }
            Err(error) => (ScheduleStatus::Failed, error, backup.last_object_key.clone()),
        };
        let output: String = output.chars().take(MAX_OUTPUT_CHARS).collect();
        let recorded = update!(ServiceBackup::query().filter(
            ServiceBackup::id.eq(self.backup_id)
                & ServiceBackup::run_id.eq(self.run_id.as_str())
                & ServiceBackup::last_status.is_in(ScheduleStatus::ACTIVE)
        ) {
            last_status: Some(status),
            last_output: Some(output.as_str()),
            last_object_key: object_key.as_deref(),
            last_run_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await?;
        if recorded > 0 {
            self.announce(backup, status, &output).await?;
        }

        Ok(())
    }

    async fn announce(&self, backup: &ServiceBackup, status: ScheduleStatus, output: &str) -> laravel::Result<()> {
        let Some(service) = Service::find(backup.service_id).await? else {
            return Ok(());
        };
        let Some(project) = Project::find(service.project_id).await? else {
            return Ok(());
        };
        let noun = match self.operation {
            BackupOperation::Backup => "Backup",
            BackupOperation::Restore => "Restore",
        };
        let (level, verb) = match status {
            ScheduleStatus::Succeeded => (NotificationLevel::Success, "succeeded"),
            _ => (NotificationLevel::Error, "failed"),
        };
        let title = format!("{noun} {} {verb} ({})", backup.name, service.name);
        InAppNotification::push(
            project.user_id,
            level,
            &title,
            output,
            Some(&format!("/services/{}", service.id)),
        )
        .await;
        let event = match service.kind {
            ServiceKind::Database => NotificationEvent::DatabaseBackup,
            _ => NotificationEvent::VolumeBackup,
        };
        notifications::dispatch_alert(project.user_id, event, &format!("[OpenOxide] {title}"), output).await;

        Ok(())
    }
}

/// Uploads a new backup, then applies retention to its siblings. A pruning failure is returned as a
/// warning because the new backup is already stored.
pub async fn back_up(
    executor: &CommandExecutor,
    service_id: u64,
    volume: &str,
    destination: &S3Destination,
    object_key: &str,
    keep_latest: usize,
    turn_off: bool,
) -> Result<Option<String>, String> {
    let operation = BackupOperation::Backup;
    let copied = transfer(
        executor,
        operation,
        service_id,
        volume,
        destination,
        object_key,
        turn_off,
    );
    if let Err(error) = copied.await {
        // A broken stream can still upload a truncated object, which retention would count as a backup...
        let _ = retention::delete(executor, destination, object_key).await;
        return Err(error);
    }
    let Some((directory, _)) = object_key.rsplit_once('/') else {
        return Ok(None);
    };

    Ok(
        retention::prune(executor, destination, directory, object_key, keep_latest)
            .await
            .err()
            .map(|error| format!("Old backups were not pruned: {error}")),
    )
}

/// Streams a live logical dump of the database to S3, then applies retention like any other backup.
pub async fn dump_database(
    executor: &CommandExecutor,
    dump: &DatabaseDump,
    destination: &S3Destination,
    object_key: &str,
    keep_latest: usize,
) -> Result<Option<String>, String> {
    let cancel = CancellationToken::new();
    // A failed dump has already removed its partial object.
    match tokio::time::timeout(
        TRANSFER_LIMIT,
        dump.runner(executor, destination).run(object_key, &cancel),
    )
    .await
    {
        Ok(done) => done.map(drop).map_err(|e| format!("Backup failed: {e}"))?,
        Err(_) => {
            let _ = retention::delete(executor, destination, object_key).await;
            return Err("The dump did not finish in time.".to_string());
        }
    }
    let Some((directory, _)) = object_key.rsplit_once('/') else {
        return Ok(None);
    };

    Ok(
        retention::prune(executor, destination, directory, object_key, keep_latest)
            .await
            .err()
            .map(|error| format!("Old backups were not pruned: {error}")),
    )
}

pub async fn restore_database(
    executor: &CommandExecutor,
    dump: &DatabaseDump,
    destination: &S3Destination,
    object_key: &str,
) -> Result<(), String> {
    let cancel = CancellationToken::new();
    match tokio::time::timeout(
        TRANSFER_LIMIT,
        dump.runner(executor, destination).run_restore(object_key, &cancel),
    )
    .await
    {
        Ok(done) => done.map(drop).map_err(|e| format!("Restore failed: {e}")),
        Err(_) => Err("The restore did not finish in time.".to_string()),
    }
}

const DUMP_PREFIX: &str = "database-backups";
const VOLUME_PREFIX: &str = "volume-backups";

/// The folder holding one rule's objects.
fn directory(backup: &ServiceBackup, default_prefix: &str) -> String {
    let prefix = backup.prefix.as_deref().unwrap_or_default().trim_matches('/');
    let prefix = if prefix.is_empty() { default_prefix } else { prefix };
    format!("{prefix}/service-{}/backup-{}", backup.service_id, backup.id)
}

/// Every folder a restore may read from: the rule's current ones and the last backup's, which
/// differs after the prefix was changed.
pub fn restore_directories(backup: &ServiceBackup) -> Vec<String> {
    let mut directories = vec![directory(backup, VOLUME_PREFIX)];
    if backup.volume_name == data_dir(backup.service_id) {
        directories.push(directory(backup, DUMP_PREFIX));
    }
    if let Some((last, _)) = backup.last_object_key.as_deref().and_then(|key| key.rsplit_once('/')) {
        directories.push(last.to_string());
    }
    directories.sort_unstable();
    directories.dedup();
    directories
}

fn file_name(extension: &str) -> String {
    let taken_at = laravel::now().to_string().replace([':', '.'], "-");
    format!("{taken_at}-{}.{extension}", laravel::str::random(6))
}

fn dump_key(backup: &ServiceBackup, dump: &DatabaseDump) -> String {
    let name = file_name(dump.dumper.file_extension());
    format!("{}/{name}", directory(backup, DUMP_PREFIX))
}

fn object_key(backup: &ServiceBackup) -> String {
    format!("{}/{}", directory(backup, VOLUME_PREFIX), file_name("tar"))
}

pub fn s3_destination(destination: &Destination) -> S3Destination {
    S3Destination {
        access_key: destination.access_key.clone(),
        secret_key: destination.secret_access_key.to_string(),
        bucket: destination.bucket.clone(),
        region: destination.region.clone(),
        endpoint: destination.endpoint.clone().unwrap_or_default(),
        provider: Some(destination.provider.clone()),
    }
}

pub fn redact(error: String, destination: &Destination) -> String {
    [destination.secret_access_key.as_str(), destination.access_key.as_str()]
        .into_iter()
        .filter(|secret| !secret.is_empty())
        .fold(error, |error, secret| error.replace(secret, "********"))
}

/// A deployment would recreate the database container in the middle of the copy.
async fn without_deployments<T>(
    service_id: u64,
    work: impl Future<Output = Result<T, String>>,
) -> laravel::Result<Result<T, String>> {
    let busy = || Err("The service is being deployed or changed. Try again later.".to_string());
    let result = cache::lock(&operation_lock(service_id), 35.minutes())?
        .get(async || {
            let deploying = Deployment::query()
                .filter(Deployment::service_id.eq(service_id) & Deployment::status.is_in(DeploymentStatus::ACTIVE))
                .exists()
                .await?;
            Ok::<_, laravel::Error>(if deploying { busy() } else { work.await })
        })
        .await?;

    Ok(result.unwrap_or_else(busy))
}

/// A Docker volume name, or the service's own database directory. Any other host path is refused.
pub fn volume_source(service_id: u64, name: &str) -> Result<VolumeSource, String> {
    if name == data_dir(service_id) {
        return Ok(VolumeSource::Directory(name.to_string()));
    }
    if !is_volume_name(name) {
        return Err(format!("Invalid Docker volume name: {name}"));
    }
    Ok(VolumeSource::Volume(name.to_string()))
}

/// Streams a named volume or database directory to or from S3 on the server behind `executor`.
/// A database directory is only consistent while its container is stopped, so it is stopped for
/// backups too; a named volume's containers are stopped to restore, and to back up with `turn_off`.
pub async fn transfer(
    executor: &CommandExecutor,
    operation: BackupOperation,
    service_id: u64,
    volume: &str,
    destination: &S3Destination,
    object_key: &str,
    turn_off: bool,
) -> Result<(), String> {
    let source = volume_source(service_id, volume)?;
    let cli = OsCli::new(executor);
    // The gRPC host runs rclone from its toolbox and has no shell for `command -v`.
    let installed = match executor {
        CommandExecutor::Agent(_) => executor.run("rclone", ["version"]).await,
        _ => cli.has_command("rclone").run().await,
    };
    if !installed.is_ok_and(|out| out.success()) {
        return Err(
            "rclone is not available on this server. Rebuild the toolbox image or run server setup again.".to_string(),
        );
    }
    // Mounting a missing source would create an empty one and report an empty backup as a success.
    let docker = cli.docker();
    match &source {
        VolumeSource::Volume(name) => docker
            .volume(name)
            .inspect_raw()
            .await
            .map(drop)
            .map_err(|e| format!("Docker volume {name} was not found: {e}"))?,
        VolumeSource::Directory(path) => cli
            .dir_api()
            .dir(path.as_str())
            .exists()
            .run()
            .await
            .map(drop)
            .map_err(|e| format!("Database directory {path} was not found: {e}"))?,
    }

    let users = match &source {
        VolumeSource::Volume(_) if operation == BackupOperation::Backup && !turn_off => None,
        VolumeSource::Volume(name) => Some(ContainerFilter::volume(name.as_str())),
        // Docker's volume filter does not match bind sources.
        VolumeSource::Directory(_) => Some(ContainerFilter::Label(
            "openoxide.service_id".into(),
            service_id.to_string(),
        )),
    };
    let users = match users {
        Some(filter) => docker
            .containers()
            .ps()
            .filter(ContainerFilter::Status(ContainerStatus::Running))
            .filter(filter)
            .list()
            .await
            .map_err(|e| format!("Could not list containers using {volume}: {e}"))?,
        None => Vec::new(),
    };

    let backup = VolumeBackup {
        source,
        service: VolumeServiceTarget::Standalone,
        turn_off: false,
    };
    let runner = VolumeBackupRunner::new(executor, &backup, destination);
    let cancel = CancellationToken::new();

    // Files must not change underneath a process while they are copied or overwritten.
    let mut stopped: Vec<Stopped> = Vec::new();
    let mut result = Ok(());
    for container in users {
        result = match swarm_service(&container.labels) {
            Some(service) => scale_to_zero(&docker, service, &mut stopped).await,
            None => docker
                .container(&container.id)
                .stop()
                .run()
                .await
                .map(|_| stopped.push(Stopped::Container(container.id.clone())))
                .map_err(|e| e.to_string()),
        }
        .map_err(|e| format!("Could not stop a container using {volume}: {e}"));
        if result.is_err() {
            break;
        }
    }
    if result.is_ok() {
        let run = async {
            match operation {
                BackupOperation::Backup => runner
                    .run(object_key, &cancel)
                    .await
                    .map_err(|e| format!("Backup failed: {e}")),
                BackupOperation::Restore => runner
                    .run_restore(object_key, &cancel)
                    .await
                    .map_err(|e| format!("Restore failed: {e}")),
            }
        };
        result = match tokio::time::timeout(TRANSFER_LIMIT, run).await {
            Ok(done) => done.map(drop),
            Err(_) => Err("The transfer did not finish in time.".to_string()),
        };
    }
    for item in stopped {
        match item {
            Stopped::Container(id) => {
                if let Err(e) = docker.container(&id).start().run().await {
                    result = Err(format!("Could not restart container {id}: {e}"));
                }
            }
            Stopped::Service { name, replicas } => {
                if let Err(e) = docker.services().scale().detach().service(&name, replicas).run().await {
                    result = Err(format!("Could not scale service {name} back to {replicas}: {e}"));
                }
            }
        }
    }
    result
}

/// The Swarm service a container is a task of, from `docker ps`'s `key=value,…` label list.
fn swarm_service(labels: &str) -> Option<&str> {
    labels
        .split(',')
        .find_map(|label| label.strip_prefix(SWARM_SERVICE_LABEL)?.strip_prefix('='))
}

/// Scales `service` to zero once, noting its replica count first, and waits for its local tasks to
/// exit.
async fn scale_to_zero(docker: &DockerCli, service: &str, stopped: &mut Vec<Stopped>) -> Result<(), String> {
    if stopped
        .iter()
        .any(|item| matches!(item, Stopped::Service { name, .. } if name == service))
    {
        return Ok(());
    }
    let inspected = docker.services().inspect(service).await.map_err(|e| e.to_string())?;
    let replicas = inspected
        .spec
        .mode
        .get("Replicated")
        .and_then(|mode| mode["Replicas"].as_u64())
        .and_then(|replicas| u32::try_from(replicas).ok())
        .ok_or_else(|| format!("Swarm service {service} is not replicated, so it cannot be scaled to zero."))?;
    // Recorded before scaling, so a partly applied scale is undone too.
    stopped.push(Stopped::Service {
        name: service.to_string(),
        replicas,
    });
    docker
        .services()
        .scale()
        .detach()
        .service(service, 0)
        .run()
        .await
        .map_err(|e| e.to_string())?;

    for _ in 0..TASK_STOP_CHECKS {
        let running = docker
            .containers()
            .ps()
            .filter(ContainerFilter::Status(ContainerStatus::Running))
            .filter(ContainerFilter::Label(SWARM_SERVICE_LABEL.into(), service.into()))
            .list()
            .await
            .map_err(|e| e.to_string())?;
        if running.is_empty() {
            return Ok(());
        }
        tokio::time::sleep(TASK_STOP_INTERVAL).await;
    }
    Err(format!("Swarm service {service} did not stop in time."))
}
