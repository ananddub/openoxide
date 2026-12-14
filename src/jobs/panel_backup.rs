use std::path::Path;
use std::time::Duration;

use laravel::db;
use laravel::model::update;
use laravel::queue::{Queueable, job};
use os::OsCli;
use os::exec::{CommandExecutor, LocalExecutor};
use os::rclone::{RcloneBuilder, RcloneCommand, RcloneTarget};
use platform::utils::backup::retention;
use tokio_util::sync::CancellationToken;

use crate::actions::system_update::database_path;
use crate::models::{Destination, InAppNotification, NotificationLevel, PanelBackup, ScheduleStatus};
use crate::services::notifications::{self, NotificationEvent};
use crate::services::panel_backup::{self, Source};

const MAX_OUTPUT_CHARS: usize = 4000;
/// Shorter than the job timeout, so a stuck upload is still recorded and cleaned up.
const UPLOAD_LIMIT: Duration = Duration::from_secs(25 * 60);

#[derive(Queueable)]
pub struct RunPanelBackup {
    pub backup_id: u64,
    pub run_id: String,
}

#[job(timeout = 30.minutes())]
impl RunPanelBackup {
    pub async fn handle(self) -> laravel::Result<()> {
        let claimed = update!(PanelBackup::query().filter(
            PanelBackup::id.eq(self.backup_id)
                & PanelBackup::run_id.eq(self.run_id.as_str())
                & PanelBackup::last_status.eq(ScheduleStatus::Queued)
        ) {
            last_status: Some(ScheduleStatus::Running),
            updated_at: laravel::now(),
        })
        .await?;
        if claimed == 0 {
            return Ok(());
        }
        let backup = PanelBackup::query().find_or_fail(self.backup_id).await?;
        let destination = Destination::query().find_or_fail(backup.destination_id).await?;

        let work = laravel::config()
            .app
            .storage_path(format!("app/panel-backups/{}", self.run_id));
        let result = run(&backup, &destination, &work).await;
        remove(&work).await;

        self.record(&backup, result.map_err(|error| destination.redact(error)))
            .await
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        let backup = PanelBackup::query().find_or_fail(self.backup_id).await?;
        self.record(&backup, Err(error.to_string())).await
    }
}

impl RunPanelBackup {
    /// Records the outcome unless a newer run has taken over the backup.
    async fn record(&self, backup: &PanelBackup, result: Result<Uploaded, String>) -> laravel::Result<()> {
        let (status, output, object_key) = match result {
            Ok((key, warning)) => {
                let mut output = format!("Backed up to {key}");
                if let Some(warning) = warning {
                    output = format!("{output}\n{warning}");
                }
                (ScheduleStatus::Succeeded, output, Some(key))
            }
            Err(error) => (ScheduleStatus::Failed, error, backup.last_object_key.clone()),
        };
        let output: String = output.chars().take(MAX_OUTPUT_CHARS).collect();
        let recorded = update!(PanelBackup::query().filter(
            PanelBackup::id.eq(self.backup_id)
                & PanelBackup::run_id.eq(self.run_id.as_str())
                & PanelBackup::last_status.is_in(ScheduleStatus::ACTIVE)
        ) {
            last_status: Some(status),
            last_output: Some(output.as_str()),
            last_object_key: object_key.as_deref(),
            last_run_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await?;
        if recorded == 0 {
            return Ok(());
        }
        let (level, title) = match status {
            ScheduleStatus::Succeeded => (NotificationLevel::Success, "Panel backup succeeded"),
            _ => (NotificationLevel::Error, "Panel backup failed"),
        };
        InAppNotification::push(backup.user_id, level, title, &output, Some("/settings/panel-backup")).await;
        notifications::dispatch_alert(
            backup.user_id,
            NotificationEvent::DatabaseBackup,
            &format!("[OpenOxide] {title}"),
            &output,
        )
        .await;

        Ok(())
    }
}

/// The object uploaded, and anything that went wrong without failing the backup.
type Uploaded = (String, Option<String>);

async fn run(backup: &PanelBackup, destination: &Destination, work: &Path) -> Result<Uploaded, String> {
    let database = database_path()?;
    // Writing takes SQLite's write lock, which the transaction holds while the files are copied.
    db::transaction(async |_| {
        update!(PanelBackup::query().filter(PanelBackup::id.eq(backup.id)) {
            updated_at: laravel::now(),
        })
        .await?;
        Ok(panel_backup::snapshot(&database, work).await)
    })
    .await
    .map_err(|e| format!("Could not lock the database: {e}"))??;

    let app = &laravel::config().app;
    let app_key = if backup.include_app_key {
        if !destination.encryption_enabled {
            return Err("APP_KEY is only uploaded to a destination with encryption enabled.".to_string());
        }
        Some(app.key.clone().ok_or("APP_KEY is not set.")?)
    } else {
        None
    };
    let source = Source {
        storage: app.storage_path(""),
        database,
        app_key,
    };
    let archive = panel_backup::archive(&source, work).await?;

    let executor = CommandExecutor::Local(LocalExecutor::new());
    let key = object_key(backup) + destination.object_suffix();
    upload(&executor, destination, &archive, &key).await?;

    let directory = key.rsplit_once('/').map_or("", |(directory, _)| directory);
    let keep_latest = usize::try_from(backup.keep_latest).unwrap_or_default();
    let warning = retention::prune(&executor, &destination.s3(), directory, &key, keep_latest)
        .await
        .err()
        .map(|error| destination.redact(format!("Old backups were not pruned: {error}")));

    Ok((key, warning))
}

async fn upload(
    executor: &CommandExecutor,
    destination: &Destination,
    archive: &Path,
    key: &str,
) -> Result<(), String> {
    let installed = OsCli::new(executor).has_command("rclone").run().await;
    if !installed.is_ok_and(|out| out.success()) {
        return Err("rclone is not installed on the panel. Install it, then run the backup again.".to_string());
    }
    let s3 = destination.s3();
    let cancel = CancellationToken::new();
    let copy = RcloneBuilder::new(RcloneCommand::Copyto)
        .source(RcloneTarget::Local {
            path: archive.to_string_lossy().into_owned(),
        })
        .destination(s3.to_object_target(key))
        // rclone's defaults back off for many minutes against an endpoint that is simply wrong.
        .retries(2)
        .low_level_retries(3)
        .connect_timeout("15s")
        .execute_cancelled(executor, &cancel);
    match tokio::time::timeout(UPLOAD_LIMIT, copy).await {
        Ok(Ok(out)) if out.success() => Ok(()),
        Ok(Ok(out)) => Err(format!("Upload failed: {}", out.stderr)),
        Ok(Err(e)) => Err(format!("Upload failed: {e}")),
        Err(_) => Err("The upload did not finish in time.".to_string()),
    }
}

/// Retention prunes by extension, so the archives get a directory of their own under the prefix.
fn object_key(backup: &PanelBackup) -> String {
    let prefix = backup.prefix.as_deref().unwrap_or_default().trim_matches('/');
    let prefix = if prefix.is_empty() { "openoxide" } else { prefix };
    let taken = laravel::now().timestamp().as_second();
    format!(
        "{prefix}/panel-backups/panel-{taken}-{}.tar.gz",
        laravel::str::random(8)
    )
}

/// The staging directory holds an unencrypted copy of the database, so it never outlives the run.
async fn remove(work: &Path) {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let Some(work) = work.to_str() else {
        return;
    };
    if let Err(error) = OsCli::new(&executor).dir(work).delete().run().await {
        tracing::warn!(%error, "panel backup staging directory was not removed");
    }
}
