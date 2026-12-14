use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

use app::console::queue_due_panel_backup;
use app::jobs::RunPanelBackup;
use app::models::{Destination, PanelBackup, ScheduleStatus, User};
use app::services::panel_backup::{Source, archive, snapshot};
use laravel::http::StatusCode;
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;

/// The job copies the database file, so these tests cannot run against an in-memory database.
static DATABASE: LazyLock<tempfile::TempDir> = LazyLock::new(|| tempfile::tempdir().unwrap());

fn file_database_app() -> Application {
    let file = DATABASE
        .path()
        .join(format!("{:?}.sqlite", std::thread::current().id()));
    std::fs::File::create(&file).unwrap();
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "sqlite".to_string()),
            ("DATABASE_URL", format!("sqlite://{}", file.display())),
        ])
        .create()
}

async fn destination(user: &User, encrypted: bool, endpoint: &str) -> laravel::Result<Destination> {
    create!(Destination {
        user_id: user.id,
        name: laravel::str::random(8),
        provider: "custom",
        bucket: "backups",
        region: "us-east-1",
        endpoint: Some(endpoint),
        access_key: "panel-access",
        secret_access_key: "panel-secret-key",
        encryption_enabled: encrypted,
        encryption_key: encrypted.then_some("correct horse battery staple"),
    })
    .await
}

async fn configured(user: &User, destination: &Destination) -> laravel::Result<PanelBackup> {
    create!(PanelBackup {
        user_id: user.id,
        destination_id: destination.id,
    })
    .await
}

fn settings(destination_id: u64) -> serde_json::Value {
    serde_json::json!({
        "destination_id": destination_id,
        "prefix": "nightly",
        "cron_expression": "0 3 * * *",
        "keep_latest": 5,
        "enabled": true,
        "include_app_key": false,
    })
}

#[laravel::test]
async fn only_the_panel_owner_manages_the_panel_backup(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let theirs = destination(&other, false, "https://s3.example.com").await?;
    configured(&owner, &destination(&owner, false, "https://s3.example.com").await?).await?;

    app.get("/settings/panel-backup")
        .acting_as(&other)
        .await
        .assert_forbidden();
    app.put("/settings/panel-backup")
        .acting_as(&other)
        .json(settings(theirs.id))
        .await
        .assert_forbidden();
    app.post("/settings/panel-backup/runs")
        .acting_as(&other)
        .await
        .assert_forbidden();
    queue.assert_nothing_pushed();
    app.get("/settings/panel-backup").acting_as(&owner).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn the_owner_saves_one_panel_backup(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let plain = destination(&owner, false, "https://s3.example.com").await?;
    let theirs = destination(&other, false, "https://s3.example.com").await?;
    let save = async |body: serde_json::Value| app.put("/settings/panel-backup").acting_as(&owner).json(body).await;

    for (field, value) in [
        ("destination_id", serde_json::json!(theirs.id)),
        ("cron_expression", serde_json::json!("daily")),
        ("include_app_key", serde_json::json!(true)),
    ] {
        let mut body = settings(plain.id);
        body[field] = value;
        save(body).await.assert_status(StatusCode::UNPROCESSABLE_ENTITY);
    }
    assert!(!PanelBackup::query().exists().await?);

    save(settings(plain.id))
        .await
        .assert_redirect_to("/settings/panel-backup");
    let mut body = settings(plain.id);
    body["keep_latest"] = 2.into();
    save(body).await.assert_redirect_to("/settings/panel-backup");

    assert_eq!(PanelBackup::query().count().await?, 1);
    let backup = PanelBackup::query().first().await?.unwrap();
    assert_eq!(backup.keep_latest, 2);
    assert_eq!(backup.prefix.as_deref(), Some("nightly"));

    app.delete(format!("/destinations/{}", plain.id))
        .acting_as(&owner)
        .await
        .assert_redirect_to("/destinations");
    assert!(Destination::find(plain.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn run_now_and_the_schedule_queue_one_backup_at_a_time(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let owner = User::factory().create().await?;
    let mut backup = configured(&owner, &destination(&owner, false, "https://s3.example.com").await?).await?;

    app.post("/settings/panel-backup/runs")
        .acting_as(&owner)
        .await
        .assert_redirect_to("/settings/panel-backup");
    app.post("/settings/panel-backup/runs")
        .acting_as(&owner)
        .await
        .assert_status(StatusCode::CONFLICT);
    queue.assert_pushed_times::<RunPanelBackup>(1);

    update!(backup {
        last_status: Some(ScheduleStatus::Succeeded),
        cron_expression: "* * * * *",
    })
    .await?;
    queue_due_panel_backup().await?;
    queue.assert_pushed_times::<RunPanelBackup>(1);
    update!(backup { enabled: true }).await?;
    queue_due_panel_backup().await?;
    queue.assert_pushed_times::<RunPanelBackup>(2);

    Ok(())
}

fn names(archive: &Path) -> Vec<String> {
    let listing = Command::new("tar").arg("-tzf").arg(archive).output().unwrap();
    assert!(listing.status.success());
    String::from_utf8(listing.stdout)
        .unwrap()
        .lines()
        .map(str::to_string)
        .collect()
}

#[laravel::test]
async fn the_archive_holds_the_database_copy_and_panel_data(_app: Application) -> laravel::Result<()> {
    let root = tempfile::tempdir()?;
    let storage = root.path().join("storage");
    let work = storage.join("app/panel-backups/run");
    for directory in [
        "app/certificates",
        "app/agent",
        "app/updates",
        "logs",
        "app/panel-backups/run",
    ] {
        std::fs::create_dir_all(storage.join(directory))?;
    }
    for file in [
        "database.sqlite",
        "database.sqlite-wal",
        "database.sqlite-shm",
        "app-key",
        "app/certificates/ca.pem",
        "app/agent/host",
        "app/updates/old",
        "logs/app.log",
    ] {
        std::fs::write(storage.join(file), file)?;
    }
    let database = storage.join("database.sqlite");

    snapshot(&database, &work).await.unwrap();
    let source = Source {
        storage: storage.clone(),
        database,
        app_key: None,
    };
    let names = names(&archive(&source, &work).await.unwrap());

    for kept in [
        "database/database.sqlite",
        "database/database.sqlite-wal",
        "./app/certificates/ca.pem",
    ] {
        assert!(names.iter().any(|name| name == kept), "missing {kept}: {names:?}");
    }
    for skipped in [
        "sqlite-shm",
        "./database.sqlite",
        "app-key",
        "app.key",
        "agent",
        "updates",
        "logs",
        "panel-backups",
    ] {
        assert!(
            !names.iter().any(|name| name.contains(skipped)),
            "kept {skipped}: {names:?}"
        );
    }

    Ok(())
}

/// `rclone serve s3` over a temporary directory, standing in for a real bucket.
struct Bucket {
    server: Child,
    root: tempfile::TempDir,
    endpoint: String,
}

impl Bucket {
    fn serve() -> Option<Self> {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("backups")).unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let address = format!("127.0.0.1:{port}");
        let server = Command::new("rclone")
            .args([
                "serve",
                "s3",
                "--addr",
                &address,
                "--auth-key",
                "panel-access,panel-secret-key",
            ])
            .arg(root.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        for _ in 0..100 {
            if TcpStream::connect(&address).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Some(Self {
            server,
            root,
            endpoint: format!("http://{address}"),
        })
    }

    fn objects(&self) -> Vec<PathBuf> {
        let directory = self.root.path().join("backups/openoxide/panel-backups");
        std::fs::read_dir(directory)
            .map(|entries| entries.map(|entry| entry.unwrap().path()).collect())
            .unwrap_or_default()
    }
}

impl Drop for Bucket {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
    }
}

async fn run(backup: &mut PanelBackup, run_id: &str) -> laravel::Result<PanelBackup> {
    update!(backup {
        last_status: Some(ScheduleStatus::Queued),
        run_id: Some(run_id),
    })
    .await?;
    RunPanelBackup {
        backup_id: backup.id,
        run_id: run_id.into(),
    }
    .handle()
    .await?;
    PanelBackup::find_or_fail(backup.id).await
}

#[laravel::test(app = file_database_app)]
async fn an_encrypted_panel_backup_can_be_downloaded_and_opened(_app: Application) -> laravel::Result<()> {
    let Some(bucket) = Bucket::serve() else {
        eprintln!("skipped: rclone is not installed");
        return Ok(());
    };
    let owner = User::factory().create().await?;
    let destination = destination(&owner, true, &bucket.endpoint).await?;
    let mut backup = configured(&owner, &destination).await?;
    update!(backup {
        keep_latest: 1,
        include_app_key: true,
    })
    .await?;

    let first = run(&mut backup, "panel-first").await?;
    assert_eq!(
        first.last_status,
        Some(ScheduleStatus::Succeeded),
        "{:?}",
        first.last_output
    );
    let second = run(&mut backup, "panel-second").await?;
    assert_eq!(
        second.last_status,
        Some(ScheduleStatus::Succeeded),
        "{:?}",
        second.last_output
    );

    let key = second.last_object_key.unwrap();
    assert!(key.ends_with(".tar.gz.bin"), "{key}");
    let objects = bucket.objects();
    assert_eq!(objects.len(), 1, "retention keeps one: {objects:?}");
    let stored = std::fs::read(&objects[0])?;
    assert!(stored.starts_with(b"RCLONE\0\0"), "the object is not encrypted");

    // The commands the panel shows for a restore.
    let home = tempfile::tempdir()?;
    let config = home.path().join("rclone.conf");
    let rclone = |args: &[&str]| {
        let status = Command::new("rclone")
            .arg("--config")
            .arg(&config)
            .args(args)
            .status()
            .unwrap();
        assert!(status.success(), "rclone {args:?}");
    };
    let endpoint = format!("endpoint={}", bucket.endpoint);
    rclone(&[
        "config",
        "create",
        "s3",
        "s3",
        "provider=Other",
        "access_key_id=panel-access",
        "secret_access_key=panel-secret-key",
        &endpoint,
    ]);
    rclone(&[
        "config",
        "create",
        "vault",
        "crypt",
        "remote=s3:backups",
        "filename_encryption=off",
        "password=correct horse battery staple",
        "--obscure",
    ]);
    let downloaded = home.path().join("panel.tar.gz");
    rclone(&[
        "copyto",
        &format!("vault:{}", key.strip_suffix(".bin").unwrap()),
        downloaded.to_str().unwrap(),
    ]);
    let names = names(&downloaded);
    for kept in ["database/database.sqlite", "app.key"] {
        assert!(names.iter().any(|name| name == kept), "missing {kept}: {names:?}");
    }
    assert!(!Path::new("storage/app/panel-backups/panel-second").exists());

    Ok(())
}

#[laravel::test(app = file_database_app)]
async fn a_failed_upload_is_recorded_without_secrets(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let destination = destination(&owner, false, "http://127.0.0.1:1").await?;
    let mut backup = configured(&owner, &destination).await?;

    let backup = run(&mut backup, "panel-unreachable").await?;

    assert_eq!(backup.last_status, Some(ScheduleStatus::Failed));
    let output = backup.last_output.unwrap();
    assert!(!output.contains("panel-secret-key"), "{output}");
    assert_eq!(backup.last_object_key, None);
    assert!(!Path::new("storage/app/panel-backups/panel-unreachable").exists());

    Ok(())
}
