use std::sync::{Arc, Mutex};

use app::console::queue_due_backups;
use app::jobs::service_backup::{back_up, transfer};
use app::jobs::{BackupOperation, RunServiceBackup};
use app::models::{Destination, Project, ScheduleStatus, Server, ServerTransport, Service, ServiceBackup, User};
use async_trait::async_trait;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use platform::utils::backup::database::S3Destination;
use tokio::sync::mpsc;

async fn fixture() -> laravel::Result<(User, ServiceBackup)> {
    let user = create!(User {
        name: "Operator",
        email: "backups@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.9",
    })
    .await?;
    update!(server {
        transport: ServerTransport::Ssh
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "backup-project",
        slug: "backup-project",
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
    })
    .await?;
    let destination = create!(Destination {
        user_id: user.id,
        name: "bucket",
        bucket: "backups",
        access_key: "AKIAEXAMPLE",
        secret_access_key: "very-secret-key",
    })
    .await?;
    let backup = create!(ServiceBackup {
        service_id: service.id,
        destination_id: Some(destination.id),
        name: "nightly",
        volume_name: "web_data",
        prefix: None::<String>,
    })
    .await?;

    Ok((user, backup))
}

#[laravel::test]
async fn running_a_backup_queues_it_once(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (user, backup) = fixture().await?;
    let run = format!("/service-backups/{}/run", backup.id);

    app.post(&run)
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", backup.service_id));
    app.post(&run)
        .acting_as(&user)
        .await
        .assert_status(StatusCode::CONFLICT);

    queue.assert_pushed_times::<RunServiceBackup>(1);
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    assert_eq!(backup.last_status, Some(ScheduleStatus::Queued));

    Ok(())
}

#[laravel::test]
async fn restoring_needs_a_successful_backup_and_ownership(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (user, mut backup) = fixture().await?;
    let restore = format!("/service-backups/{}/restores", backup.id);

    app.post(&restore)
        .acting_as(&user)
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);

    update!(backup {
        last_object_key: Some("volume-backups/one.tar")
    })
    .await?;
    let stranger = create!(User {
        name: "Stranger",
        email: "stranger@example.com",
        password: "password123",
    })
    .await?;
    app.post(&restore).acting_as(&stranger).await.assert_forbidden();
    queue.assert_nothing_pushed();

    app.post(&restore)
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/services/{}", backup.service_id));
    queue.assert_pushed_times::<RunServiceBackup>(1);

    Ok(())
}

#[laravel::test]
async fn a_server_without_an_ssh_key_records_a_failed_run(_app: Application) -> laravel::Result<()> {
    let (_, mut backup) = fixture().await?;
    update!(backup {
        last_status: Some(ScheduleStatus::Queued),
        run_id: Some("run-1"),
    })
    .await?;

    RunServiceBackup {
        backup_id: backup.id,
        run_id: "run-1".into(),
        operation: BackupOperation::Backup,
    }
    .handle()
    .await?;

    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    assert_eq!(backup.last_status, Some(ScheduleStatus::Failed));
    assert!(backup.last_output.is_some_and(|output| output.contains("SSH key")));
    assert_eq!(backup.last_object_key, None);

    Ok(())
}

/// Records every command and its stdin; `fail` makes commands mentioning it exit 1.
#[derive(Debug, Default)]
struct Recorder {
    commands: Mutex<Vec<String>>,
    fail: Option<&'static str>,
}

#[async_trait]
impl AgentTransport for Recorder {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let line = format!(
            "{} {} {}",
            request.program,
            request.args.join(" "),
            String::from_utf8_lossy(&request.stdin)
        );
        let failed = self.fail.is_some_and(|fail| line.contains(fail));
        if line.starts_with("docker container ls") || line.starts_with("docker ps") {
            let _ = output
                .send(ExecStreamEvent::Stdout(
                    br#"{"ID":"abc123","Names":"web","State":"running"}"#.to_vec(),
                ))
                .await;
        }
        if line.starts_with("docker volume inspect") {
            let _ = output.send(ExecStreamEvent::Stdout(b"[{}]".to_vec())).await;
        }
        self.commands.lock().unwrap().push(line);
        Ok(i32::from(failed))
    }
}

fn destination() -> S3Destination {
    S3Destination {
        access_key: "AKIAEXAMPLE".into(),
        secret_key: "very-secret-key".into(),
        bucket: "backups".into(),
        region: "auto".into(),
        endpoint: String::new(),
        provider: None,
    }
}

async fn recorded(operation: BackupOperation, volume: &str, fail: Option<&'static str>) -> (bool, Vec<String>) {
    let recorder = Arc::new(Recorder {
        fail,
        ..Default::default()
    });
    let executor = CommandExecutor::Agent(AgentExecutor::new(recorder.clone()));
    let result = transfer(&executor, operation, 1, volume, &destination(), "p/one.tar").await;
    let commands = recorder.commands.lock().unwrap().clone();

    (result.is_ok(), commands)
}

#[tokio::test]
async fn a_backup_streams_the_volume_through_rclone() {
    let (ok, commands) = recorded(BackupOperation::Backup, "web_data", None).await;

    assert!(ok, "{commands:?}");
    let script = commands.last().unwrap();
    assert!(script.starts_with("sh "));
    assert!(script.contains("web_data"));
    assert!(script.contains("'rcat'"));
}

#[tokio::test]
async fn a_restore_stops_the_containers_using_the_volume_and_restarts_them_after_failure() {
    let (ok, commands) = recorded(BackupOperation::Restore, "web_data", Some("'cat'")).await;

    assert!(!ok);
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(position("stop") < position("'cat'"));
    assert!(position("'cat'") < position("start"));
}

#[tokio::test]
async fn host_paths_and_missing_volumes_are_never_mounted() {
    let (ok, commands) = recorded(BackupOperation::Backup, "/etc", None).await;
    assert!(!ok);
    assert!(commands.is_empty());

    let (ok, commands) = recorded(BackupOperation::Backup, "gone", Some("volume inspect")).await;
    assert!(!ok);
    assert!(!commands.iter().any(|line| line.contains("rcat")));
}

/// Answers `lsf` with `listing` and fails commands mentioning `fail`.
#[derive(Debug)]
struct Bucket {
    listing: &'static str,
    fail: Option<&'static str>,
    commands: Mutex<Vec<String>>,
}

#[async_trait]
impl AgentTransport for Bucket {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let line = format!(
            "{} {} {}",
            request.program,
            request.args.join(" "),
            String::from_utf8_lossy(&request.stdin)
        );
        let failed = self.fail.is_some_and(|fail| line.contains(fail));
        if line.contains("'lsf'") {
            let _ = output.send(ExecStreamEvent::Stdout(self.listing.into())).await;
        }
        if line.starts_with("docker volume inspect") {
            let _ = output.send(ExecStreamEvent::Stdout(b"[{}]".to_vec())).await;
        }
        self.commands.lock().unwrap().push(line);
        Ok(i32::from(failed))
    }
}

const LISTING: &str = "old.tar\t1\t2026-01-01 02:00:00\n\
    new.tar\t1\t2026-01-04 02:00:00\n\
    notes.txt\t1\t2025-01-01 00:00:00\n\
    middle.tar\t1\t2026-01-02 02:00:00\n\
    older.tar\t1\t2025-12-31 02:00:00\n";

async fn backed_up(keep_latest: usize, fail: Option<&'static str>) -> (Result<Option<String>, String>, Vec<String>) {
    let bucket = Arc::new(Bucket {
        listing: LISTING,
        fail,
        commands: Mutex::default(),
    });
    let executor = CommandExecutor::Agent(AgentExecutor::new(bucket.clone()));
    let result = back_up(&executor, 1, "web_data", &destination(), "p/new.tar", keep_latest).await;
    let commands = bucket.commands.lock().unwrap().clone();

    (result, commands)
}

fn deletions(commands: &[String]) -> Vec<&str> {
    commands
        .iter()
        .filter(|line| line.contains("'delete'"))
        .filter_map(|line| line.split("backups/").nth(1))
        .map(|key| key.trim_end().trim_end_matches('\''))
        .collect()
}

#[tokio::test]
async fn retention_deletes_only_the_backups_beyond_keep_latest() {
    let (result, commands) = backed_up(2, None).await;

    assert_eq!(result, Ok(None));
    assert_eq!(deletions(&commands), ["p/old.tar", "p/older.tar"]);

    let (_, commands) = backed_up(0, None).await;
    assert!(deletions(&commands).is_empty());
}

#[tokio::test]
async fn a_failed_upload_removes_its_partial_object_and_prunes_nothing() {
    let (result, commands) = backed_up(1, Some("'rcat'")).await;

    assert!(result.is_err());
    assert_eq!(deletions(&commands), ["p/new.tar"]);
}

#[tokio::test]
async fn a_pruning_failure_is_only_a_warning() {
    let (result, _) = backed_up(1, Some("'lsf'")).await;

    assert!(result.is_ok_and(|warning| warning.is_some_and(|warning| warning.contains("not pruned"))));
}

#[laravel::test]
async fn due_enabled_backups_are_queued_once(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (_, mut backup) = fixture().await?;
    update!(backup {
        cron_expression: "0 2 * * *",
        enabled: false,
    })
    .await?;
    app.travel_to("2030-01-07T02:00:10Z".parse::<Timestamp>()?);

    queue_due_backups().await?;
    queue.assert_nothing_pushed();

    update!(backup { enabled: true }).await?;
    queue_due_backups().await?;
    queue_due_backups().await?;
    queue.assert_pushed_times::<RunServiceBackup>(1);

    Ok(())
}

#[laravel::test]
async fn backup_runs_are_throttled(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let (user, backup) = fixture().await?;
    let run = format!("/service-backups/{}/run", backup.id);

    for _ in 0..10 {
        app.post(&run).acting_as(&user).await;
    }
    app.post(&run)
        .acting_as(&user)
        .await
        .assert_status(StatusCode::TOO_MANY_REQUESTS);

    Ok(())
}

#[tokio::test]
async fn a_database_directory_is_backed_up_with_its_container_stopped() {
    let (ok, commands) = recorded(BackupOperation::Backup, "/opt/openoxide/db/1/data", None).await;

    assert!(ok, "{commands:?}");
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(position("openoxide.service_id=1") < position("stop"));
    assert!(position("stop") < position("'rcat'"));
    assert!(position("'rcat'") < position("start"));
    assert!(commands[position("'rcat'")].contains("/opt/openoxide/db/1/data:/volume_data"));

    let (ok, commands) = recorded(BackupOperation::Backup, "/opt/openoxide/db/2/data", None).await;
    assert!(!ok);
    assert!(commands.is_empty());
}

#[tokio::test]
async fn a_database_directory_is_only_replaced_by_a_complete_restore() {
    let directory = "/opt/openoxide/db/1/data";

    let (ok, commands) = recorded(BackupOperation::Restore, directory, Some("'cat'")).await;
    assert!(!ok);
    assert!(!commands.iter().any(|line| line.starts_with("mv ")), "{commands:?}");

    let (ok, commands) = recorded(BackupOperation::Restore, directory, None).await;
    assert!(ok, "{commands:?}");
    let moves: Vec<&str> = commands
        .iter()
        .filter(|line| line.starts_with("mv "))
        .map(|line| line.trim_end())
        .collect();
    assert_eq!(
        moves,
        [
            format!("mv {directory} {directory}.previous"),
            format!("mv {directory}.restore {directory}")
        ]
    );
}

#[laravel::test]
async fn editing_a_backup_rule_needs_ownership(app: Application) -> laravel::Result<()> {
    let (owner, backup) = fixture().await?;
    let url = format!("/service-backups/{}", backup.id);
    let changes = serde_json::json!({
        "name": "weekly",
        "volume_name": "data",
        "cron_expression": "0 3 * * 0",
        "keep_latest": 3,
        "enabled": false,
    });
    let stranger = create!(User {
        name: "Stranger",
        email: "stranger-edit@example.com",
        password: "secret-password",
    })
    .await?;

    app.patch(&url)
        .acting_as(&stranger)
        .json(changes.clone())
        .await
        .assert_status(StatusCode::FORBIDDEN);

    app.patch(&url)
        .acting_as(&owner)
        .json(changes)
        .await
        .assert_redirect_to(format!("/services/{}", backup.service_id));
    let saved = ServiceBackup::find_or_fail(backup.id).await?;
    assert_eq!(saved.name, "weekly");
    assert_eq!(saved.keep_latest, 3);
    assert!(!saved.enabled);

    Ok(())
}
