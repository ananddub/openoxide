use std::time::Duration;

use laravel::cache;
use laravel::db::Condition;
use laravel::model::update;
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use os::OsCli;
use os::docker::DockerCli;
use os::docker::query::filter::{ContainerFilter, ContainerStatus};
use os::exec::CommandExecutor;
use platform::utils::backup::database::{DatabaseDumper, ENCRYPTED_SUFFIX, S3Destination};
use platform::utils::backup::retention::{self, StoredObject};
use platform::utils::backup::volume::{VolumeBackup, VolumeBackupRunner, VolumeServiceTarget, VolumeSource};
use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::actions::backups::{logical_dump, target, volume_source};
use crate::actions::deployments::operation_lock;
use crate::models::{
    Deployment, DeploymentStatus, InAppNotification, NotificationLevel, Project, ScheduleStatus, Server, Service,
    ServiceBackup, ServiceBackupRun, ServiceKind,
};
use crate::services::deploy::DatabaseDump;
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

/// History entries kept per rule.
const KEPT_RUNS: usize = 100;

// Jobs queued before the history table spell the variants capitalised.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum BackupOperation {
    #[serde(alias = "Backup")]
    Backup,
    #[serde(alias = "Restore")]
    Restore,
}

/// The object a run used, anything that went wrong without failing it, and what the bucket holds
/// next to a new backup.
struct Outcome {
    object_key: String,
    warning: Option<String>,
    stored: Vec<StoredObject>,
}

#[derive(Queueable)]
pub struct RunServiceBackup {
    pub backup_id: u64,
    pub run_id: String,
    pub operation: BackupOperation,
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
        let run = ServiceBackupRun::query().filter(self.history()).first().await?;
        update!(ServiceBackupRun::query().filter(self.history()) {
            status: ScheduleStatus::Running,
            started_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await?;

        let chosen_destination = run.as_ref().and_then(|run| run.destination_id);
        let (server, destination) = match target(&backup, chosen_destination).await? {
            Ok(target) => target,
            Err(reason) => return self.record(&backup, Err(reason.to_string())).await,
        };
        let service = Service::query().find_or_fail(backup.service_id).await?;
        // A restore carries its own choices; the rule may have been edited since it was queued.
        let restoring = run.as_ref().filter(|_| self.operation == BackupOperation::Restore);
        let restored_key = restoring
            .and_then(|run| run.object_key.clone())
            .or_else(|| backup.last_object_key.clone())
            .unwrap_or_default();
        let volume = restoring
            .and_then(|run| run.volume_name.clone())
            .unwrap_or_else(|| backup.volume_name.clone());
        let database = restoring.and_then(|run| run.database_name.clone());
        let dump = logical_dump(&service, &backup, &volume)
            .map(|dump| dump.map(|dump| dump.with_database(database.as_deref())));
        let restoring_dump = backup.compose_service.is_some()
            || !restored_key
                .strip_suffix(ENCRYPTED_SUFFIX)
                .unwrap_or(&restored_key)
                .ends_with(".tar");
        let object_key = match self.operation {
            // Redis keeps serving from its append-only file, so only a copy of its directory restores it.
            BackupOperation::Backup => match &dump {
                Some(Ok(dump)) if !is_redis(dump) => {
                    new_key(&backup, "database-backups", dump.dumper.file_extension()) + destination.object_suffix()
                }
                _ => new_key(&backup, "volume-backups", "tar") + destination.object_suffix(),
            },
            BackupOperation::Restore => restored_key,
        };
        let logical = match self.operation {
            BackupOperation::Backup => dump.as_ref().is_some_and(|dump| !dump.as_ref().is_ok_and(is_redis)),
            BackupOperation::Restore => dump.is_some() && restoring_dump,
        };
        // Boxed: with every kind of transfer inline, the job overflows a worker thread's stack.
        let transferred = Box::pin(async {
            let server = swarm_backup_server(&service, server, logical).await?;
            let server = ServerExecutor::new(&server)?;
            let mut executor = server.command_executor().await?;
            // A compose database has no directory shared with the host, so its dump has to be piped.
            if logical && backup.compose_service.is_some() && matches!(executor, CommandExecutor::Agent(_)) {
                executor = server.ssh_command_executor().await?;
            }
            let s3 = destination.s3();
            destination.readable(&object_key)?;
            let keep_latest = usize::try_from(backup.keep_latest).unwrap_or_default();
            // A database directory is copied while stopped; a logical dump is taken from the live
            // container, which is also how old `.tar` backups of a database stay restorable.
            let warning = match (self.operation, &dump) {
                (BackupOperation::Backup, Some(Ok(dump))) if logical => {
                    dump_database(&executor, dump, &s3, &object_key, keep_latest).await?
                }
                (BackupOperation::Restore, Some(Ok(dump))) if logical => {
                    restore_database(&executor, dump, &s3, &object_key).await?;
                    None
                }
                (_, Some(Err(reason))) if logical => return Err(reason.clone()),
                (BackupOperation::Backup, _) => {
                    back_up(
                        &executor,
                        backup.service_id,
                        &volume,
                        &s3,
                        &object_key,
                        keep_latest,
                        backup.turn_off,
                    )
                    .await?
                }
                (BackupOperation::Restore, _) => {
                    transfer(
                        &executor,
                        self.operation,
                        backup.service_id,
                        &volume,
                        &s3,
                        &object_key,
                        backup.turn_off,
                    )
                    .await?;
                    None
                }
            };
            // Sizes and what retention removed are only history, so a failed listing is not an error.
            let stored = match object_key.rsplit_once('/') {
                Some((directory, _)) if self.operation == BackupOperation::Backup => {
                    retention::list(&executor, &s3, directory).await.unwrap_or_default()
                }
                _ => Vec::new(),
            };
            Ok((warning, stored))
        });
        let stops_containers = match volume_source(backup.service_id, &volume) {
            Ok(VolumeSource::Directory(_)) => !logical,
            Ok(VolumeSource::Volume(_)) => self.operation == BackupOperation::Backup && backup.turn_off,
            Err(_) => false,
        };
        let result = match stops_containers {
            true => without_deployments(backup.service_id, transferred).await?,
            false => transferred.await,
        }
        .map(|(warning, stored)| Outcome {
            object_key,
            warning: warning.map(|warning| destination.redact(warning)),
            stored,
        })
        .map_err(|error| destination.redact(error));

        self.record(&backup, result).await
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        let backup = ServiceBackup::query().find_or_fail(self.backup_id).await?;
        self.record(&backup, Err(error.to_string())).await
    }
}

impl RunServiceBackup {
    fn history(&self) -> Condition {
        ServiceBackupRun::service_backup_id.eq(self.backup_id) & ServiceBackupRun::run_id.eq(self.run_id.as_str())
    }

    /// Records the outcome unless a newer run has taken over the backup.
    async fn record(&self, backup: &ServiceBackup, result: Result<Outcome, String>) -> laravel::Result<()> {
        let (status, output, used_key, stored) = match result {
            Ok(Outcome {
                object_key,
                warning,
                stored,
            }) => {
                let verb = match self.operation {
                    BackupOperation::Backup => "Backed up to",
                    BackupOperation::Restore => "Restored from",
                };
                let mut output = format!("{verb} {object_key}");
                if let Some(warning) = warning {
                    output = format!("{output}\n{warning}");
                }
                (ScheduleStatus::Succeeded, output, Some(object_key), stored)
            }
            Err(error) => (ScheduleStatus::Failed, error, None, Vec::new()),
        };
        let last_object_key = match self.operation {
            BackupOperation::Backup => used_key.clone().or_else(|| backup.last_object_key.clone()),
            BackupOperation::Restore => backup.last_object_key.clone(),
        };
        let output: String = output.chars().take(MAX_OUTPUT_CHARS).collect();
        // History goes first, so the page that reloads on the rule's change already sees it.
        self.record_history(status, &output, used_key.as_deref(), &stored)
            .await?;
        let recorded = update!(ServiceBackup::query().filter(
            ServiceBackup::id.eq(self.backup_id)
                & ServiceBackup::run_id.eq(self.run_id.as_str())
                & ServiceBackup::last_status.is_in(ScheduleStatus::ACTIVE)
        ) {
            last_status: Some(status),
            last_output: Some(output.as_str()),
            last_object_key: last_object_key.as_deref(),
            last_run_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await?;
        if recorded > 0 {
            self.announce(backup, status, &output).await?;
        }

        Ok(())
    }

    async fn record_history(
        &self,
        status: ScheduleStatus,
        output: &str,
        object_key: Option<&str>,
        stored: &[StoredObject],
    ) -> laravel::Result<()> {
        let Some(mut run) = ServiceBackupRun::query()
            .filter(self.history() & ServiceBackupRun::status.is_in(ScheduleStatus::ACTIVE))
            .first()
            .await?
        else {
            return Ok(());
        };
        let size = stored
            .iter()
            .find(|object| Some(object.key.as_str()) == object_key)
            .map(|object| i64::try_from(object.size).unwrap_or(i64::MAX));
        let object_key = object_key.map(str::to_string).or_else(|| run.object_key.clone());
        update!(run {
            status: status,
            output: Some(output),
            object_key: object_key.as_deref(),
            size_bytes: size,
            finished_at: Some(laravel::now()),
        })
        .await?;

        let runs = ServiceBackupRun::query()
            .filter(ServiceBackupRun::service_backup_id.eq(self.backup_id))
            .order_by(ServiceBackupRun::id.desc())
            .get()
            .await?;
        // Only a listing that shows the new object can be trusted to say which others are gone.
        if let Some((directory, _)) = run.object_key.as_deref().and_then(|key| key.rsplit_once('/'))
            && run.size_bytes.is_some()
        {
            let pruned: Vec<u64> = runs
                .iter()
                .filter(|old| old.destination_id == run.destination_id && !old.pruned)
                .filter(|old| {
                    old.object_key.as_deref().is_some_and(|key| {
                        key.rsplit_once('/').is_some_and(|(parent, _)| parent == directory)
                            && !stored.iter().any(|object| object.key == key)
                    })
                })
                .map(|old| old.id)
                .collect();
            if !pruned.is_empty() {
                update!(ServiceBackupRun::query().filter(ServiceBackupRun::id.is_in(pruned)) { pruned: true }).await?;
            }
        }
        let expired: Vec<u64> = runs.iter().skip(KEPT_RUNS).map(|run| run.id).collect();
        if !expired.is_empty() {
            ServiceBackupRun::query()
                .filter(ServiceBackupRun::id.is_in(expired))
                .delete()
                .await?;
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

fn is_redis(dump: &DatabaseDump) -> bool {
    matches!(dump.dumper, DatabaseDumper::Redis { .. })
}

/// `<prefix>/service-<id>/backup-<id>/[<file name>-]<UTC time>-<random>.<extension>`. Retention works
/// inside that last directory.
fn new_key(backup: &ServiceBackup, default_prefix: &str, extension: &str) -> String {
    let prefix = backup.prefix.as_deref().unwrap_or_default().trim_matches('/');
    let prefix = if prefix.is_empty() { default_prefix } else { prefix };
    let name = backup.file_name.as_deref().filter(|name| !name.is_empty());
    let name = name.map(|name| format!("{name}-")).unwrap_or_default();
    format!(
        "{prefix}/service-{}/backup-{}/{name}{}-{}.{extension}",
        backup.service_id,
        backup.id,
        laravel::now().strftime("%Y%m%dT%H%M%SZ"),
        laravel::str::random(8),
    )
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

/// Where a Swarm service's backup runs: the node holding its data. Databases are single-replica and
/// pinned, so refusing anything else keeps a dump or a stopped-directory copy consistent.
async fn swarm_backup_server(service: &Service, server: Server, logical: bool) -> Result<Server, String> {
    if !service.on_swarm() {
        return Ok(server);
    }
    let settings = service.swarm()?;
    if crate::services::deploy::swarm::distribute::spreads_across_nodes(
        &settings,
        u64::try_from(service.replicas).unwrap_or(1),
    ) {
        return Err("A Swarm service can only be backed up with a single replica; scale it to 1 first.".into());
    }
    let control = server.control_server().await?;
    let docker = crate::services::swarm::docker(&control)?;
    let status = crate::services::swarm::status(&docker).await?;
    let here = crate::services::swarm::node_hostname(&docker, status.node_id.as_deref()).await;
    let Some(pinned) = settings.pinned_node.filter(|pinned| Some(pinned) != here.as_ref()) else {
        return Ok(control);
    };
    let owner = Project::query()
        .find_or_fail(service.project_id)
        .await
        .map_err(|e| e.to_string())?
        .user_id;
    let node = crate::services::swarm::node_server(&docker, owner, &pinned)
        .await?
        .ok_or_else(|| format!("The data lives on node {pinned}. Add it as a server to back this service up."))?;
    if !logical {
        // Stopping the service means scaling it, which only a manager can do.
        return Err(format!(
            "The data directory is on worker node {pinned}; use a logical database dump, or pin the service to a manager."
        ));
    }
    Ok(node)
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
