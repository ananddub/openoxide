use std::sync::{Arc, Mutex};

use app::actions::backups::logical_dump;
use app::actions::deployments::operation_lock;
use app::console::queue_due_backups;
use app::jobs::service_backup::{back_up, dump_database, lock_owner_key, restart_stopped, restore_database, transfer};
use app::jobs::{BackupOperation, RunServiceBackup};
use app::models::{
    Destination, Project, ScheduleStatus, Server, ServerTransport, Service, ServiceBackup, ServiceBackupRun,
    ServiceKind, User,
};
use app::services::deploy::{DatabaseDump, data_dir};
use async_trait::async_trait;
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use platform::utils::backup::database::{ContainerTarget, DatabaseDumper, DbCredentials, S3Destination, Scratch};
use platform::utils::backup::retention;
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

#[laravel::test]
async fn a_multi_replica_swarm_service_is_refused_a_backup(_app: Application) -> laravel::Result<()> {
    let (_, mut backup) = fixture().await?;
    let mut service = Service::find_or_fail(backup.service_id).await?;
    update!(service {
        deploy_mode: app::models::DeployMode::Swarm,
        replicas: 3,
    })
    .await?;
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
    assert!(
        backup
            .last_output
            .is_some_and(|output| output.contains("single replica"))
    );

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
        passphrase: None,
    }
}

async fn recorded(operation: BackupOperation, volume: &str, fail: Option<&'static str>) -> (bool, Vec<String>) {
    let recorder = Arc::new(Recorder {
        fail,
        ..Default::default()
    });
    let executor = CommandExecutor::Agent(AgentExecutor::new(recorder.clone()));
    let result = transfer(&executor, operation, 1, volume, &destination(), "p/one.tar", false).await;
    let commands = recorder.commands.lock().unwrap().clone();

    (result.is_ok(), commands)
}

#[laravel::test]
async fn a_backup_stages_the_volume_for_rclone_without_a_shell(_app: Application) {
    let (ok, commands) = recorded(BackupOperation::Backup, "web_data", None).await;

    assert!(ok, "{commands:?}");
    assert!(!commands.iter().any(|line| line.starts_with("sh ")), "{commands:?}");
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(position("tar cf /stage/") < position("rclone copyto"));
    assert!(commands[position("tar cf /stage/")].contains("web_data:/volume_data"));
    assert!(
        commands[position("tar cf /stage/")].contains("ubuntu:24.04"),
        "{commands:?}"
    );
    let upload = &commands[position("rclone copyto")];
    assert!(upload.starts_with("env RCLONE_CONFIG_DEST_"), "{upload}");
    assert!(upload.contains("/var/lib/openoxide/backups/"));
    assert!(upload.contains("dest_s3:backups/p/one.tar"));
    assert!(
        commands
            .last()
            .unwrap()
            .starts_with("rm -f /var/lib/openoxide/backups/")
    );
}

#[laravel::test]
async fn a_restore_stops_the_containers_using_the_volume_and_restarts_them_after_failure(_app: Application) {
    let (ok, commands) = recorded(BackupOperation::Restore, "web_data", Some("rclone copyto")).await;

    assert!(!ok);
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(position("stop") < position("rclone copyto"));
    assert!(position("rclone copyto") < position("start"));
    assert!(
        commands
            .iter()
            .any(|line| line.starts_with("rm -f /var/lib/openoxide/backups/"))
    );
}

/// A volume used by a three-replica stack service whose task exits once it is scaled to zero.
#[derive(Debug, Default)]
struct Stack {
    fail: Option<&'static str>,
    global: bool,
    commands: Mutex<Vec<String>>,
}

#[async_trait]
impl AgentTransport for Stack {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let line = format!("{} {}", request.program, request.args.join(" "));
        let failed = self.fail.is_some_and(|fail| line.contains(fail));
        let scaled_down = self
            .commands
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.ends_with("7_web=0"));
        let reply = if line.starts_with("docker ps") || line.starts_with("docker container ls") {
            (!scaled_down).then_some(concat!(
                r#"{"ID":"abc123","Labels":"com.docker.stack.namespace=7,"#,
                r#"com.docker.swarm.service.name=7_web","State":"running"}"#,
            ))
        } else if line.starts_with("docker service inspect") {
            Some(match self.global {
                true => r#"[{"Spec":{"Mode":{"Global":{}}}}]"#,
                false => r#"[{"Spec":{"Mode":{"Replicated":{"Replicas":3}}}}]"#,
            })
        } else if line.starts_with("docker volume inspect") {
            Some("[{}]")
        } else {
            None
        };
        if let Some(reply) = reply {
            let _ = output.send(ExecStreamEvent::Stdout(reply.as_bytes().to_vec())).await;
        }
        self.commands.lock().unwrap().push(line);
        Ok(i32::from(failed))
    }
}

async fn restored_stack(stack: Stack) -> (Result<(), String>, Vec<String>) {
    let stack = Arc::new(stack);
    let executor = CommandExecutor::Agent(AgentExecutor::new(stack.clone()));
    let result = transfer(
        &executor,
        BackupOperation::Restore,
        7,
        "web_data",
        &destination(),
        "p/one.tar",
        false,
    )
    .await;
    let commands = stack.commands.lock().unwrap().clone();

    (result, commands)
}

#[laravel::test]
async fn a_stack_service_is_scaled_to_zero_and_back_around_a_restore(_app: Application) {
    for fail in [None, Some("rclone copyto")] {
        let (result, commands) = restored_stack(Stack {
            fail,
            ..Default::default()
        })
        .await;

        assert_eq!(result.is_ok(), fail.is_none(), "{result:?} {commands:?}");
        let position = |needle: &str| {
            commands
                .iter()
                .position(|line| line.trim_end().ends_with(needle))
                .unwrap_or_else(|| panic!("{needle} missing from {commands:?}"))
        };
        let down = position("service scale --detach 7_web=0");
        let up = position("service scale --detach 7_web=3");
        let download = commands.iter().position(|line| line.contains("rclone copyto")).unwrap();
        assert!(down < download && download < up);
        assert!(!commands.iter().any(|line| line.starts_with("docker container stop")));
        assert!(!commands.iter().any(|line| line.starts_with("docker stop")));
    }
}

#[laravel::test]
async fn a_global_stack_service_is_left_alone_and_nothing_is_restored_over_it(_app: Application) {
    let (result, commands) = restored_stack(Stack {
        global: true,
        ..Default::default()
    })
    .await;

    assert!(result.unwrap_err().contains("not replicated"));
    assert!(!commands.iter().any(|line| line.contains("service scale")));
    assert!(!commands.iter().any(|line| line.contains("copyto")));
}

#[tokio::test]
async fn host_paths_and_missing_volumes_are_never_mounted() {
    let (ok, commands) = recorded(BackupOperation::Backup, "/etc", None).await;
    assert!(!ok);
    assert!(commands.is_empty());

    let (ok, commands) = recorded(BackupOperation::Backup, "gone", Some("volume inspect")).await;
    assert!(!ok);
    assert!(!commands.iter().any(|line| line.contains("copyto")));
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
        if line.contains("rclone lsf") {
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
    let result = back_up(
        &executor,
        1,
        "web_data",
        &destination(),
        "p/new.tar",
        keep_latest,
        false,
    )
    .await;
    let commands = bucket.commands.lock().unwrap().clone();

    (result, commands)
}

fn deletions(commands: &[String]) -> Vec<&str> {
    commands
        .iter()
        .filter(|line| line.contains("rclone delete"))
        .filter_map(|line| line.split("backups/").nth(1))
        .map(str::trim_end)
        .collect()
}

#[laravel::test]
async fn retention_deletes_only_the_backups_beyond_keep_latest(_app: Application) {
    let (result, commands) = backed_up(2, None).await;

    assert_eq!(result, Ok(None));
    assert_eq!(deletions(&commands), ["p/old.tar", "p/older.tar"]);

    let (_, commands) = backed_up(0, None).await;
    assert!(deletions(&commands).is_empty());
}

#[laravel::test]
async fn a_failed_upload_removes_its_partial_object_and_prunes_nothing(_app: Application) {
    let (result, commands) = backed_up(1, Some("rclone copyto")).await;

    assert!(result.is_err());
    assert_eq!(deletions(&commands), ["p/new.tar"]);
}

#[laravel::test]
async fn a_pruning_failure_is_only_a_warning(_app: Application) {
    let (result, _) = backed_up(1, Some("rclone lsf")).await;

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

#[laravel::test]
async fn a_database_directory_is_backed_up_with_its_container_stopped(_app: Application) {
    let (ok, commands) = recorded(BackupOperation::Backup, "/opt/openoxide/db/1/data", None).await;

    assert!(ok, "{commands:?}");
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(position("openoxide.service_id=1") < position("stop"));
    assert!(position("stop") < position("tar cf /stage/"));
    assert!(position("tar cf /stage/") < position("rclone copyto"));
    assert!(position("rclone copyto") < position("start"));
    assert!(commands[position("tar cf /stage/")].contains("/opt/openoxide/db/1/data:/volume_data"));

    let (ok, commands) = recorded(BackupOperation::Backup, "/opt/openoxide/db/2/data", None).await;
    assert!(!ok);
    assert!(commands.is_empty());
}

#[laravel::test]
async fn a_database_directory_is_only_replaced_by_a_complete_restore(_app: Application) {
    let directory = "/opt/openoxide/db/1/data";

    let (ok, commands) = recorded(BackupOperation::Restore, directory, Some("rclone copyto")).await;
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
            format!("mv -f {directory} {directory}.previous"),
            format!("mv -f {directory}.restore {directory}")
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

/// Finds the container only by its exact name, as OpenOxide's own containers are (no swarm label).
#[derive(Debug, Default)]
struct PlainContainers {
    commands: Mutex<Vec<String>>,
    fail: Option<&'static str>,
}

#[async_trait]
impl AgentTransport for PlainContainers {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let line = format!("{} {}", request.program, request.args.join(" "));
        if line.contains("container ls") && line.contains("name=^openoxide-svc-1$") {
            let _ = output
                .send(ExecStreamEvent::Stdout(
                    br#"{"ID":"abc123","Names":"openoxide-svc-1","State":"running"}"#.to_vec(),
                ))
                .await;
        }
        let failed = self.fail.is_some_and(|fail| line.contains(fail));
        self.commands.lock().unwrap().push(line);
        Ok(i32::from(failed))
    }
}

fn postgres_dump() -> DatabaseDump {
    DatabaseDump {
        dumper: DatabaseDumper::Postgres {
            creds: DbCredentials {
                user: "app".into(),
                password: "secret".into(),
                database: "shop".into(),
            },
            target: ContainerTarget {
                service_name: "openoxide-svc-1".into(),
            },
        },
        scratch: Some(Scratch {
            host_dir: "/opt/openoxide/db/1/data".into(),
            container_dir: "/var/lib/postgresql/data".into(),
        }),
        compose: None,
    }
}

async fn dumped(fail: Option<&'static str>, restore: bool) -> (Result<(), String>, Vec<String>) {
    let transport = Arc::new(PlainContainers {
        fail,
        ..Default::default()
    });
    let executor = CommandExecutor::Agent(AgentExecutor::new(transport.clone()));
    let key = "database-backups/service-1/backup-1/new.dump.gz";
    let result = if restore {
        restore_database(&executor, &postgres_dump(), &destination(), key).await
    } else {
        dump_database(&executor, &postgres_dump(), &destination(), key, 0)
            .await
            .map(drop)
    };
    let commands = transport.commands.lock().unwrap().clone();

    (result, commands)
}

#[tokio::test]
async fn a_database_dump_runs_in_the_live_container_found_by_name_and_is_staged_for_rclone() {
    let (result, commands) = dumped(None, false).await;

    assert_eq!(result, Ok(()), "{commands:?}");
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(!commands.iter().any(|line| line.contains(" stop ")), "{commands:?}");
    assert!(position("pg_isready") < position("pg_dump"));
    assert!(position("pg_dump") < position("rclone copyto"));
    assert!(commands[position("pg_dump")].contains("> '/var/lib/postgresql/data/.openoxide-dump-"));
    assert!(commands[position("rclone copyto")].contains("/opt/openoxide/db/1/data/.openoxide-dump-"));
    assert!(
        commands[position("rclone copyto")].contains("dest_s3:backups/database-backups/service-1/backup-1/new.dump.gz")
    );
    assert!(
        commands
            .last()
            .unwrap()
            .starts_with("rm -f /opt/openoxide/db/1/data/.openoxide-dump-")
    );
}

#[tokio::test]
async fn a_failed_dump_leaves_no_staged_file_and_no_partial_object() {
    for failing in ["pg_dump", "rclone copyto"] {
        let (result, commands) = dumped(Some(failing), false).await;

        assert!(result.is_err(), "{failing}");
        assert!(
            commands
                .iter()
                .any(|line| line.starts_with("rm -f /opt/openoxide/db/1/data/.openoxide-dump-"))
        );
        assert!(
            commands
                .iter()
                .any(|line| line.contains("rclone delete") && line.contains("new.dump.gz")),
            "{commands:?}"
        );
    }
}

#[tokio::test]
async fn a_database_restore_downloads_then_loads_the_dump_into_the_live_container() {
    let (result, commands) = dumped(None, true).await;

    assert_eq!(result, Ok(()), "{commands:?}");
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(position("rclone copyto") < position("pg_restore"));
    assert!(commands[position("pg_restore")].contains("< '/var/lib/postgresql/data/.openoxide-dump-"));
    assert!(
        commands
            .last()
            .unwrap()
            .starts_with("rm -f /opt/openoxide/db/1/data/.openoxide-dump-")
    );
}

#[laravel::test]
async fn a_backup_rule_can_keep_every_backup_and_refuses_what_could_never_run(app: Application) -> laravel::Result<()> {
    let (owner, backup) = fixture().await?;
    let url = format!("/service-backups/{}", backup.id);
    let rule = |volume: &str, cron: &str, keep_latest: i32| {
        serde_json::json!({
            "name": "nightly",
            "volume_name": volume,
            "cron_expression": cron,
            "keep_latest": keep_latest,
            "turn_off": true,
        })
    };

    for (changes, field) in [
        (rule("/etc", "0 2 * * *", 7), "volume_name"),
        (rule("web_data", "99 * * * *", 7), "cron_expression"),
        (rule("web_data", "daily", 7), "cron_expression"),
        (rule("web_data", "0 2 * * *", -1), "keep_latest"),
    ] {
        app.patch(&url)
            .acting_as(&owner)
            .json(changes)
            .await
            .assert_invalid(&[field]);
    }

    app.patch(&url)
        .acting_as(&owner)
        .json(rule("web_data", "0 2 * * *", 0))
        .await
        .assert_redirect_to(format!("/services/{}", backup.service_id));
    let saved = ServiceBackup::find_or_fail(backup.id).await?;
    assert_eq!(saved.keep_latest, 0);
    assert!(saved.turn_off);

    Ok(())
}

#[laravel::test]
async fn a_volume_backup_can_stop_its_containers_while_copying(_app: Application) {
    let recorder = Arc::new(Recorder::default());
    let executor = CommandExecutor::Agent(AgentExecutor::new(recorder.clone()));

    let result = transfer(
        &executor,
        BackupOperation::Backup,
        1,
        "web_data",
        &destination(),
        "p/one.tar",
        true,
    )
    .await;

    let commands = recorder.commands.lock().unwrap().clone();
    assert!(result.is_ok(), "{commands:?}");
    let position = |needle: &str| commands.iter().position(|line| line.contains(needle)).unwrap();
    assert!(position("stop") < position("tar cf /stage/"));
    assert!(position("rclone copyto") < position("start"));
}

async fn saved_destination(user_id: u64, name: &str) -> laravel::Result<Destination> {
    create!(Destination {
        user_id: user_id,
        name: name,
        bucket: "backups",
        access_key: "AKIAEXAMPLE",
        secret_access_key: "very-secret-key",
    })
    .await
}

async fn runs_of(backup_id: u64) -> laravel::Result<Vec<ServiceBackupRun>> {
    let runs = ServiceBackupRun::query()
        .filter(ServiceBackupRun::service_backup_id.eq(backup_id))
        .order_by(ServiceBackupRun::id.asc())
        .get()
        .await?;
    Ok(runs.into_iter().collect())
}

/// Runs the queued job the way a worker would.
async fn work(backup_id: u64, operation: BackupOperation) -> laravel::Result<()> {
    let backup = ServiceBackup::find_or_fail(backup_id).await?;
    RunServiceBackup {
        backup_id,
        run_id: backup.run_id.unwrap_or_default(),
        operation,
    }
    .handle()
    .await
}

#[laravel::test]
async fn every_run_keeps_its_own_history_entry(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let (user, backup) = fixture().await?;
    let run = format!("/service-backups/{}/run", backup.id);

    // The server has no SSH key, so each run fails as soon as it tries to connect.
    for _ in 0..2 {
        app.post(&run).acting_as(&user).await;
        work(backup.id, BackupOperation::Backup).await?;
    }

    let runs = runs_of(backup.id).await?;
    assert_eq!(runs.len(), 2);
    for run in &runs {
        assert_eq!(run.operation, BackupOperation::Backup);
        assert_eq!(run.status, ScheduleStatus::Failed);
        assert_eq!(run.destination_id, backup.destination_id);
        assert_eq!(run.volume_name.as_deref(), Some("web_data"));
        assert!(run.output.as_deref().is_some_and(|output| output.contains("SSH key")));
        assert!(run.started_at.is_some() && run.finished_at.is_some());
    }

    Ok(())
}

#[laravel::test]
async fn a_restore_can_read_another_destination_into_another_volume(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (user, backup) = fixture().await?;
    let other = saved_destination(user.id, "old-install").await?;

    // A fresh install has no last backup, only objects in a bucket.
    app.post(format!("/service-backups/{}/restores", backup.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "destination_id": other.id,
            "object_key": "volume-backups/service-9/backup-4/one.tar",
            "volume_name": "web_data_copy",
        }))
        .await
        .assert_redirect_to(format!("/services/{}", backup.service_id));

    queue.assert_pushed_times::<RunServiceBackup>(1);
    let run = runs_of(backup.id).await?.remove(0);
    assert_eq!(run.operation, BackupOperation::Restore);
    assert_eq!(run.destination_id, Some(other.id));
    assert_eq!(
        run.object_key.as_deref(),
        Some("volume-backups/service-9/backup-4/one.tar")
    );
    assert_eq!(run.volume_name.as_deref(), Some("web_data_copy"));

    Ok(())
}

#[laravel::test]
async fn a_restore_refuses_what_it_cannot_load(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let (user, backup) = fixture().await?;
    let restore = format!("/service-backups/{}/restores", backup.id);
    let stranger = create!(User {
        name: "Stranger",
        email: "stranger-restore@example.com",
        password: "password123",
    })
    .await?;
    let theirs = saved_destination(stranger.id, "theirs").await?;

    app.post(&restore)
        .acting_as(&user)
        .json(serde_json::json!({ "destination_id": theirs.id, "object_key": "a.tar" }))
        .await
        .assert_forbidden();
    for body in [
        serde_json::json!({ "object_key": "a.dump.gz" }),
        serde_json::json!({ "object_key": "../a.tar" }),
        serde_json::json!({ "object_key": "a.tar", "volume_name": "/etc" }),
        serde_json::json!({ "object_key": "a.tar", "database_name": "shop" }),
    ] {
        app.post(&restore)
            .acting_as(&user)
            .json(body.clone())
            .header("Accept", "application/json")
            .await
            .assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
    queue.assert_nothing_pushed();

    Ok(())
}

async fn database_service(backup: &ServiceBackup, db_kind: &str) -> laravel::Result<String> {
    let mut service = Service::query().find_or_fail(backup.service_id).await?;
    update!(service {
        kind: ServiceKind::Database,
        db_kind: Some(db_kind),
        db_name: Some("shop"),
    })
    .await?;
    let directory = data_dir(service.id);
    let mut backup = ServiceBackup::find_or_fail(backup.id).await?;
    update!(backup {
        volume_name: directory.as_str()
    })
    .await?;

    Ok(directory)
}

#[laravel::test]
async fn a_database_restore_may_choose_the_database_where_the_engine_allows_it(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let (user, backup) = fixture().await?;
    database_service(&backup, "postgres").await?;
    let restore = format!("/service-backups/{}/restores", backup.id);

    app.post(&restore)
        .acting_as(&user)
        .json(serde_json::json!({ "object_key": "p/one.dump.gz", "database_name": "shop_copy" }))
        .await
        .assert_redirect_to(format!("/services/{}", backup.service_id));
    let run = runs_of(backup.id).await?.remove(0);
    assert_eq!(run.database_name.as_deref(), Some("shop_copy"));

    database_service(&backup, "mariadb").await?;
    let mut stored = ServiceBackup::find_or_fail(backup.id).await?;
    update!(stored {
        last_status: Some(ScheduleStatus::Succeeded)
    })
    .await?;
    app.post(&restore)
        .acting_as(&user)
        .json(serde_json::json!({ "object_key": "p/one.sql.gz", "database_name": "shop_copy" }))
        .header("Accept", "application/json")
        .await
        .assert_status(StatusCode::UNPROCESSABLE_ENTITY);

    Ok(())
}

#[laravel::test]
async fn a_rule_dumps_the_database_it_names(_app: Application) -> laravel::Result<()> {
    let (_, backup) = fixture().await?;
    let directory = database_service(&backup, "postgres").await?;
    let mut backup = ServiceBackup::find_or_fail(backup.id).await?;
    let service = Service::query().find_or_fail(backup.service_id).await?;
    let database = |backup: &ServiceBackup| {
        logical_dump(&service, backup, &directory)
            .and_then(Result::ok)
            .and_then(|dump| dump.database().map(str::to_string))
    };

    assert_eq!(database(&backup).as_deref(), Some("shop"));
    update!(backup {
        database_name: Some("reporting")
    })
    .await?;
    assert_eq!(database(&backup).as_deref(), Some("reporting"));
    assert!(logical_dump(&service, &backup, "some_volume").is_none());

    Ok(())
}

#[laravel::test]
async fn compose_database_rules_are_validated_and_keep_their_password(app: Application) -> laravel::Result<()> {
    let (user, backup) = fixture().await?;
    let store = format!("/services/{}/backups", backup.service_id);
    let rule = serde_json::json!({
        "destination_id": backup.destination_id,
        "name": "stack-db",
        "compose_service": "db",
        "db_type": "mysql",
        "database_name": "shop",
        "db_password": "root-secret",
        "file_name": "shop-prod",
    });
    let post = |body: serde_json::Value| {
        app.post(&store)
            .acting_as(&user)
            .json(body)
            .header("Accept", "application/json")
    };

    // The fixture's service is an application, which has no compose services.
    post(rule.clone()).await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    let mut service = Service::query().find_or_fail(backup.service_id).await?;
    update!(service {
        kind: ServiceKind::Compose
    })
    .await?;
    for (field, value) in [
        ("db_type", serde_json::json!("redis")),
        ("database_name", serde_json::json!(null)),
        ("compose_service", serde_json::json!("-db")),
        ("file_name", serde_json::json!("shop.prod")),
        ("prefix", serde_json::json!("a/../b")),
    ] {
        let mut wrong = rule.clone();
        wrong[field] = value;
        post(wrong).await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
    post(rule.clone())
        .await
        .assert_redirect_to(format!("/services/{}", backup.service_id));

    let saved = ServiceBackup::query()
        .filter(ServiceBackup::name.eq("stack-db"))
        .first()
        .await?
        .expect("saved rule");
    assert_eq!(saved.volume_name, "");
    assert_eq!(saved.file_name.as_deref(), Some("shop-prod"));
    assert!(!serde_json::to_string(&saved)?.contains("root-secret"));

    let mut edit = rule.clone();
    edit["db_password"] = serde_json::json!(null);
    app.patch(format!("/service-backups/{}", saved.id))
        .acting_as(&user)
        .json(edit)
        .await;
    let saved = ServiceBackup::find_or_fail(saved.id).await?;
    assert_eq!(
        saved.db_password_encrypted.map(|password| password.into_inner()),
        Some("root-secret".to_string())
    );

    Ok(())
}

async fn compose_commands(compose_type: Option<&str>) -> laravel::Result<(u64, Vec<String>)> {
    let (_, backup) = fixture().await?;
    let mut service = Service::query().find_or_fail(backup.service_id).await?;
    update!(service {
        kind: ServiceKind::Compose,
        compose_type: compose_type
    })
    .await?;
    let dump =
        DatabaseDump::compose(&service, "db", "postgres", Some("shop"), Some("app"), "secret").expect("compose dump");
    let transport = Arc::new(Containers::default());
    let executor = CommandExecutor::Agent(AgentExecutor::new(transport.clone()));
    // With no directory shared with the host, a transport that cannot pipe stops after the check.
    let result = dump_database(&executor, &dump, &destination(), "p/one.dump.gz", 0).await;
    assert!(result.is_err_and(|error| error.contains("cannot pipe")));
    let commands = transport.0.lock().unwrap().clone();

    Ok((service.id, commands))
}

/// Has a running container whatever it is asked for.
#[derive(Debug, Default)]
struct Containers(Mutex<Vec<String>>);

#[async_trait]
impl AgentTransport for Containers {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        let line = format!("{} {}", request.program, request.args.join(" "));
        if line.contains("container ls") {
            let _ = output
                .send(ExecStreamEvent::Stdout(
                    br#"{"ID":"abc123","Names":"db","State":"running"}"#.to_vec(),
                ))
                .await;
        }
        self.0.lock().unwrap().push(line);
        Ok(0)
    }
}

#[laravel::test]
async fn a_compose_database_is_found_by_its_project_and_service(_app: Application) -> laravel::Result<()> {
    let (id, commands) = compose_commands(None).await?;

    let lookup = &commands[0];
    assert!(lookup.contains(&format!("com.docker.compose.project={id}")), "{lookup}");
    assert!(lookup.contains("com.docker.compose.service=db"), "{lookup}");
    assert!(commands.iter().any(|line| line.contains("pg_isready")), "{commands:?}");

    Ok(())
}

#[laravel::test]
async fn a_stack_database_is_found_by_its_swarm_service(_app: Application) -> laravel::Result<()> {
    let (id, commands) = compose_commands(Some("STACK")).await?;

    assert!(
        commands[0].contains(&format!("com.docker.swarm.service.name={id}_db")),
        "{commands:?}"
    );

    Ok(())
}

#[tokio::test]
async fn a_bucket_folder_is_listed_with_full_keys() {
    let bucket = Arc::new(Bucket {
        listing: "service-1/backup-1/new.dump.gz\t42\t2026-01-04 02:00:00\n",
        fail: None,
        commands: Mutex::default(),
    });
    let executor = CommandExecutor::Agent(AgentExecutor::new(bucket.clone()));

    let objects = retention::list_recursive(&executor, &destination(), "database-backups")
        .await
        .unwrap();

    assert_eq!(objects[0].key, "database-backups/service-1/backup-1/new.dump.gz");
    assert_eq!(objects[0].size, 42);
    assert!(bucket.commands.lock().unwrap()[0].contains("--recursive"));
}

#[laravel::test]
async fn an_encrypted_object_is_transferred_through_rclone_crypt(_app: Application) -> laravel::Result<()> {
    let recorder = Arc::new(Recorder::default());
    let executor = CommandExecutor::Agent(AgentExecutor::new(recorder.clone()));
    let destination = S3Destination {
        passphrase: Some("correct horse battery staple".into()),
        ..destination()
    };
    transfer(
        &executor,
        BackupOperation::Backup,
        1,
        "web_data",
        &destination,
        "p/one.tar.bin",
        false,
    )
    .await
    .unwrap();

    let commands = recorder.commands.lock().unwrap().clone();
    let upload = commands.iter().find(|line| line.contains("copyto")).unwrap();
    assert!(upload.contains("RCLONE_CONFIG_DEST_CRYPT_TYPE=crypt"), "{upload}");
    assert!(upload.contains("RCLONE_CONFIG_DEST_CRYPT_REMOTE=dest_wrapped_s3:backups/"));
    assert!(upload.trim_end().ends_with("dest_crypt:p/one.tar"), "{upload}");
    assert!(!upload.contains("horse"), "the passphrase must be obscured");

    Ok(())
}

#[laravel::test]
async fn a_failed_directory_swap_removes_the_staging_directory_and_restores_the_old_one(_app: Application) {
    let directory = data_dir(1);
    let failing = format!("mv -f {directory}.restore");
    let failing: &'static str = Box::leak(failing.into_boxed_str());
    let (ok, commands) = recorded(BackupOperation::Restore, &directory, Some(failing)).await;

    assert!(!ok);
    let swap = commands.iter().position(|line| line.starts_with(failing)).unwrap();
    assert!(
        commands[swap..]
            .iter()
            .any(|line| line.contains(".restore") && line.starts_with("rm "))
    );
    assert!(
        commands[swap..]
            .iter()
            .any(|line| line.starts_with("mv -f ") && line.contains(".previous"))
    );
}

#[laravel::test]
async fn containers_a_dead_worker_stopped_are_started_from_the_journal(_app: Application) -> laravel::Result<()> {
    #[derive(Debug)]
    struct Hangs(Recorder);
    #[async_trait]
    impl AgentTransport for Hangs {
        async fn execute(
            &self,
            request: AgentCommandRequest,
            output: mpsc::Sender<ExecStreamEvent>,
        ) -> ExecResult<i32> {
            if request.program == "docker" && request.args.iter().any(|arg| arg == "stop") {
                let _ = output.send(ExecStreamEvent::Stdout(Vec::new())).await;
            }
            if request.args.iter().any(|arg| arg.contains("rclone")) || request.program == "rclone" {
                if request.args.first().is_some_and(|arg| arg == "version") {
                    return self.0.execute(request, output).await;
                }
                std::future::pending::<()>().await;
            }
            self.0.execute(request, output).await
        }
    }

    let hanging = Arc::new(Hangs(Recorder::default()));
    let executor = CommandExecutor::Agent(AgentExecutor::new(hanging.clone()));
    // Dropping the transfer is what a dead worker does: nothing after the stop runs.
    let abandoned = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        transfer(
            &executor,
            BackupOperation::Backup,
            7,
            "web_data",
            &destination(),
            "p/one.tar",
            true,
        ),
    )
    .await;
    assert!(abandoned.is_err());
    assert!(
        hanging
            .0
            .commands
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.contains("stop"))
    );
    assert!(
        !hanging
            .0
            .commands
            .lock()
            .unwrap()
            .iter()
            .any(|line| line.starts_with("docker container start"))
    );

    let recorder = Arc::new(Recorder::default());
    let fresh = CommandExecutor::Agent(AgentExecutor::new(recorder.clone()));
    restart_stopped(&fresh, 7, "web_data")
        .await
        .map_err(laravel::Error::msg)?;
    let commands = recorder.commands.lock().unwrap().clone();
    assert!(
        commands
            .iter()
            .any(|line| line.starts_with("docker container start") && line.contains("abc123")),
        "{commands:?}"
    );

    restart_stopped(&fresh, 7, "web_data")
        .await
        .map_err(laravel::Error::msg)?;
    assert_eq!(
        recorder
            .commands
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.starts_with("docker container start"))
            .count(),
        1
    );

    Ok(())
}

#[laravel::test]
async fn a_dead_backup_releases_the_service_lock_it_held(_app: Application) -> laravel::Result<()> {
    let (_, mut backup) = fixture().await?;
    update!(backup {
        last_status: Some(ScheduleStatus::Running),
        run_id: Some("run-1"),
    })
    .await?;
    let name = operation_lock(backup.service_id);
    let held = laravel::cache::lock(&name, 35.minutes())?;
    assert!(held.acquire().await?);
    laravel::cache::put(&lock_owner_key("run-1"), held.owner(), 1.day()).await?;

    RunServiceBackup {
        backup_id: backup.id,
        run_id: "run-1".into(),
        operation: BackupOperation::Backup,
    }
    .failed(&laravel::Error::msg("attempted more than its 1 `tries` allow"))
    .await?;

    let next = laravel::cache::lock(&name, 30.seconds())?;
    assert!(next.acquire().await?, "the dead run's lock is still held");
    let backup = ServiceBackup::find_or_fail(backup.id).await?;
    assert_eq!(backup.last_status, Some(ScheduleStatus::Failed));

    Ok(())
}
