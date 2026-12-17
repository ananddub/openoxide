//! The Swarm updater host against a stand-in `docker` that records its arguments and answers like Swarm.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::Duration;

use app::services::update::Store;
use app::services::update::runner::Host;
use app::services::update::swarm::{SwarmHost, SwarmHostSettings};
use os::docker::DockerCli;

const OLD: &str = "dubeyanand/openoxide@sha256:0000000000000000000000000000000000000000000000000000000000000001";
const NEW: &str = "dubeyanand/openoxide@sha256:0000000000000000000000000000000000000000000000000000000000000002";

fn fake_docker(dir: &Path) -> DockerCli {
    let script = dir.join("docker");
    let calls = dir.join("calls");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho \"$@\" >> {calls}\ncase \"$*\" in\n\
             *\"service inspect\"*) echo '[{{\"ID\":\"svc\"}}]' ;;\n\
             *\"image inspect\"*) echo '[{{\"Id\":\"sha256:1\"}}]' ;;\n\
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

fn host(dir: &Path, image: &str) -> SwarmHost {
    let run_dir = dir.join("run");
    std::fs::create_dir_all(&run_dir).unwrap();
    SwarmHost::new(SwarmHostSettings {
        docker: fake_docker(dir),
        store: Store::new(dir.join("updates")),
        run_dir,
        database: dir.join("database.sqlite"),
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
    let host = host(dir.path(), "dubeyanand/openoxide:latest");

    assert!(host.prepare().await.unwrap_err().contains("digest"));
    assert!(calls(dir.path()).is_empty());
}

#[tokio::test]
async fn a_pinned_release_is_checked_against_the_panel_service_without_pulling_a_local_image() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), NEW);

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
async fn the_update_rolls_only_the_panel_service() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), NEW);

    host.stop().await.unwrap();
    host.migrate().await.unwrap();
    host.activate().await.unwrap();
    host.start().await.unwrap();

    let updates: Vec<_> = calls(dir.path())
        .into_iter()
        .filter(|call| call.contains("service update"))
        .collect();
    assert_eq!(updates.len(), 1, "{updates:?}");
    assert!(updates[0].ends_with("openoxide-panel_panel") && updates[0].contains(NEW));
}

#[tokio::test]
async fn rolling_back_puts_the_previous_image_on_the_service() {
    let dir = tempfile::tempdir().unwrap();
    let host = host(dir.path(), NEW);

    host.activate().await.unwrap();
    host.restore(false).await.unwrap();
    host.start().await.unwrap();

    let update = calls(dir.path())
        .into_iter()
        .rfind(|call| call.contains("service update") && call.ends_with("openoxide-panel_panel"))
        .unwrap();
    assert!(update.contains(OLD) && !update.contains(NEW), "{update}");
}

#[tokio::test]
async fn a_backup_copies_the_database_file_and_a_restore_puts_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let database = dir.path().join("database.sqlite");
    std::fs::write(&database, "accounts\n").unwrap();
    let host = host(dir.path(), NEW);

    host.backup().await.unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("run/backup/database/database")).unwrap(),
        "accounts\n"
    );

    std::fs::write(&database, "broken\n").unwrap();
    host.restore(true).await.unwrap();
    assert_eq!(std::fs::read_to_string(&database).unwrap(), "accounts\n");
}
