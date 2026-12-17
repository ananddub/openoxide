//! The Swarm updater host against a stand-in `docker` that records its arguments and answers like Swarm.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use app::services::update::Store;
use app::services::update::runner::Host;
use app::services::update::swarm::{SwarmDatabase, SwarmHost, SwarmHostSettings};
use os::docker::DockerCli;

const OLD: &str = "dubeyanand/openoxide@sha256:0000000000000000000000000000000000000000000000000000000000000001";
const NEW: &str = "dubeyanand/openoxide@sha256:0000000000000000000000000000000000000000000000000000000000000002";

/// `job` is the state `service ps` reports for the migration job.
fn fake_docker(dir: &Path, job: &str) -> DockerCli {
    let script = dir.join("docker");
    let calls = dir.join("calls");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$@\" >> {calls}\ncase \"$*\" in\n\
             *\"service ps\"*) echo '{{\"ID\":\"t\",\"CurrentState\":\"{job}\",\"DesiredState\":\"Running\",\"Error\":\"exit 1\"}}' ;;\n\
             *\"service inspect\"*) echo '[{{\"ID\":\"svc\"}}]' ;;\n\
             *\"image inspect\"*) echo '[{{\"Id\":\"sha256:1\"}}]' ;;\n\
             *\"pg_dump\"*) echo 'CREATE TABLE accounts (id int);' ;;\n\
             *\" ps \"*|*\" ls \"*) echo 'openoxide-panel_postgres.1.abc' ;;\n\
             esac\n",
            calls = calls.display(),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    DockerCli::with_executable(&script)
}

fn calls(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join("calls"))
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

fn host(dir: &Path, job: &str, image: &str, database: SwarmDatabase) -> SwarmHost {
    let run_dir = dir.join("run");
    std::fs::create_dir_all(&run_dir).unwrap();
    SwarmHost::new(SwarmHostSettings {
        docker: fake_docker(dir, job),
        store: Store::new(dir.join("updates")),
        run_dir,
        database,
        image: image.into(),
        current_image: OLD.into(),
        from_version: "v1.0.0".into(),
        to_version: "v1.1.0".into(),
        health_timeout: Duration::from_secs(3),
    })
}

#[tokio::test]
async fn a_release_without_a_digest_is_refused_before_anything_is_touched() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(
        dir.path(),
        "Complete",
        "dubeyanand/openoxide:latest",
        SwarmDatabase::Postgres,
    );

    assert!(host.prepare().await.unwrap_err().contains("digest"));
    assert!(calls(dir.path()).is_empty());
}

#[tokio::test]
async fn a_pinned_release_is_checked_against_the_panel_service_without_pulling_a_local_image() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), "Complete", NEW, SwarmDatabase::Postgres);

    host.prepare().await.unwrap();

    let calls = calls(dir.path());
    assert!(
        calls
            .iter()
            .any(|call| call.contains("service inspect") && call.contains("openoxide-panel_panel"))
    );
    assert!(!calls.iter().any(|call| call.contains("pull")), "{calls:?}");
}

#[tokio::test]
async fn migrations_run_once_as_a_job_before_the_panel_service_moves() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), "Complete 2 seconds ago", NEW, SwarmDatabase::Postgres);

    host.stop().await.unwrap();
    host.migrate().await.unwrap();
    host.activate().await.unwrap();
    host.start().await.unwrap();

    let calls = calls(dir.path());
    let migrate = calls
        .iter()
        .position(|call| {
            call.contains("service update") && call.contains("openoxide-panel_panel-migrate") && call.contains(NEW)
        })
        .expect("the job runs the new image");
    let roll = calls
        .iter()
        .position(|call| {
            call.contains("service update") && call.ends_with("openoxide-panel_panel") && call.contains(NEW)
        })
        .expect("the panel service rolls to the new image");
    assert!(migrate < roll, "{calls:?}");
}

#[tokio::test]
async fn a_failed_migration_job_stops_the_update_with_the_task_error() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), "Failed 1 second ago", NEW, SwarmDatabase::Postgres);

    let error = host.migrate().await.unwrap_err();

    assert!(
        error.contains("Migration failed") && error.contains("exit 1"),
        "{error}"
    );
}

#[tokio::test]
async fn rolling_back_puts_the_previous_image_on_the_service() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), "Complete", NEW, SwarmDatabase::Postgres);

    host.activate().await.unwrap();
    // The dump is what a backup left; without one a database restore must refuse.
    assert!(host.restore(true).await.is_err());
    host.start().await.unwrap();

    let update = calls(dir.path())
        .into_iter()
        .rfind(|call| call.contains("service update") && call.ends_with("openoxide-panel_panel"))
        .unwrap();
    assert!(update.contains(OLD) && !update.contains(NEW), "{update}");
}

#[tokio::test]
async fn a_postgres_backup_is_a_private_dump_taken_through_the_database_service() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), "Complete", NEW, SwarmDatabase::Postgres);

    host.backup().await.unwrap();

    let dump = dir.path().join("run/backup/database.sql");
    assert!(
        std::fs::read_to_string(&dump)
            .unwrap()
            .contains("CREATE TABLE accounts")
    );
    assert_eq!(std::fs::metadata(&dump).unwrap().permissions().mode() & 0o777, 0o600);
    let recorded = calls(dir.path());
    assert!(
        recorded
            .iter()
            .any(|call| call.contains("pg_dump") && call.contains("openoxide")),
        "{recorded:?}"
    );

    // A dump exists now, so a restore pipes it back into psql.
    host.restore(true).await.unwrap();
    assert!(
        calls(dir.path())
            .iter()
            .any(|call| call.contains("psql") && call.contains("ON_ERROR_STOP=1"))
    );
}

#[tokio::test]
async fn a_sqlite_backup_copies_the_database_file() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("database.sqlite");
    std::fs::write(&database, "accounts\n").unwrap();
    let host = host(dir.path(), "Complete", NEW, SwarmDatabase::Sqlite(database));

    host.backup().await.unwrap();

    assert_eq!(
        std::fs::read_to_string(dir.path().join("run/backup/database/database")).unwrap(),
        "accounts\n"
    );
}
