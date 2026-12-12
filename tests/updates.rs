//! Dashboard updates: release trust, the update state machine, who may start one, and what stays
//! read-only meanwhile. Real restarts are covered in `update_binary.rs` and `update_docker.rs`.

use std::sync::Mutex;

use app::actions::system_update::{self, PanelContainer};
use app::config::update::Update;
use app::models::{AgentStatus, Server, User};
use app::services::update::database;
use app::services::update::journal::{BeginError, unix_now};
use app::services::update::release::{self, Manifest};
use app::services::update::runner::{self, Host};
use app::services::update::{AgentOutcome, AgentState, Phase, Run, Store};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;

// Test-only keys; nothing real trusts them.
const PRIVATE_KEY: &str = "-----BEGIN PRIVATE KEY-----\nMC4CAQAwBQYDK2VwBCIEINyKKho4RYxu1GmXZs1gKw/OOibPII2XcQD1LX92Zkmd\n-----END PRIVATE KEY-----\n";
const PUBLIC_KEY: &str = "MCowBQYDK2VwAyEAYyvQUNBDu9UsUwbbEwEJKePeQ9fctk2uaNuUkXnm13M=";
const OTHER_PRIVATE_KEY: &str = "-----BEGIN PRIVATE KEY-----\nMC4CAQAwBQYDK2VwBCIEILGyTOfm2cSs9ZZLRA+Pno/1LvDEDaM11dkLkJzoULW6\n-----END PRIVATE KEY-----\n";

fn update_dir() -> String {
    tempfile::tempdir().unwrap().keep().to_string_lossy().into_owned()
}

fn update_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("OPENOXIDE_UPDATE_DIR", update_dir()),
            ("OPENOXIDE_UPDATE_PUBLIC_KEY", PUBLIC_KEY.to_string()),
            ("OPENOXIDE_UPDATE_MODE", "binary".to_string()),
            ("OPENOXIDE_UPDATE_FEED", "https://updates.test/release.jwt".to_string()),
            ("DATABASE_URL", format!("sqlite://{}/panel.sqlite", update_dir())),
        ])
        .create()
}

fn manifest(version: &str) -> Manifest {
    Manifest {
        version: version.into(),
        channel: "stable".into(),
        published_at: unix_now(),
        notes: "Faster deploys.".into(),
        min_version: None,
        artifacts: Default::default(),
        image: None,
    }
}

fn signed(manifest: &Manifest) -> String {
    release::sign(manifest, PRIVATE_KEY.as_bytes()).unwrap()
}

fn key() -> String {
    format!("-----BEGIN PUBLIC KEY-----\n{PUBLIC_KEY}\n-----END PUBLIC KEY-----\n")
}

#[test]
fn only_stable_manifests_signed_with_the_release_key_are_trusted() {
    let token = signed(&manifest("v9.0.0"));
    assert_eq!(release::verify(&token, &key()).unwrap().version, "v9.0.0");

    let mut parts: Vec<&str> = token.split('.').collect();
    let forged = signed(&manifest("v10.0.0"));
    parts[1] = forged.split('.').nth(1).unwrap();
    assert!(release::verify(&parts.join("."), &key()).is_err());

    let other = release::sign(&manifest("v9.0.0"), OTHER_PRIVATE_KEY.as_bytes()).unwrap();
    assert!(release::verify(&other, &key()).is_err());
    assert!(release::verify("eyJhbGciOiJub25lIn0.eyJ2ZXJzaW9uIjoidjkuMC4wIn0.", &key()).is_err());

    let mut beta = manifest("v9.0.0");
    beta.channel = "beta".into();
    assert!(release::verify(&signed(&beta), &key()).is_err());
    assert!(release::verify(&signed(&manifest("v9.0.0-rc.1")), &key()).is_err());
}

#[test]
fn upgrades_go_forward_and_respect_the_oldest_supported_version() {
    assert!(release::is_newer("v1.10.0", "v1.9.9"));
    assert!(!release::is_newer("v1.0.0", "v1.0.0"));
    assert!(release::incompatibility(&manifest("v1.0.0"), "v2.0.0").is_some());

    let mut next = manifest("v3.0.0");
    next.min_version = Some("v2.0.0".into());
    assert!(release::incompatibility(&next, "v2.4.0").is_none());
    assert!(release::incompatibility(&next, "v1.9.0").unwrap().contains("v2.0.0"));
}

#[test]
fn only_sqlite_databases_can_be_rolled_back() {
    assert_eq!(
        database::sqlite_path("sqlite:///data/panel.sqlite?mode=rwc").unwrap(),
        std::path::PathBuf::from("/data/panel.sqlite")
    );
    assert!(database::sqlite_path("postgres://db/panel").is_err());
    assert!(database::sqlite_path("sqlite::memory:").is_err());
}

#[test]
fn one_update_runs_at_a_time_until_its_updater_is_gone() {
    let store = Store::new(update_dir());
    let first = Run::new("v1.0.0", "v1.1.0", "admin@example.com");
    store.begin(&first).unwrap();

    let second = Run::new("v1.0.0", "v1.1.0", "admin@example.com");
    assert!(matches!(store.begin(&second), Err(BeginError::AlreadyRunning)));

    let lock = store.lock_updater(&first.id).unwrap();
    assert!(lock.is_some());
    assert!(store.lock_updater(&first.id).unwrap().is_none());

    let mut lost = first.clone();
    lost.updated_at = unix_now() - 3600;
    store.save(&lost).unwrap();
    store.begin(&second).unwrap();
    assert_eq!(store.current().unwrap().id, second.id);
}

#[test]
fn a_silent_but_beating_updater_is_not_abandoned() {
    let store = Store::new(update_dir());
    let mut run = Run::new("v1.0.0", "v1.1.0", "admin@example.com");
    run.phase = Phase::Verifying;
    run.updated_at = unix_now() - 3600;
    std::fs::create_dir_all(store.run_dir(&run.id)).unwrap();
    assert!(store.is_abandoned(&run));
    store.beat(&run.id).unwrap();
    assert!(!store.is_abandoned(&run));
}

/// Records the steps the state machine takes; `failing` steps report an error.
#[derive(Default)]
struct FakeHost {
    steps: Mutex<Vec<String>>,
    failing: Vec<&'static str>,
}

impl FakeHost {
    fn failing(step: &'static str) -> Self {
        Self {
            failing: vec![step],
            ..Self::default()
        }
    }

    fn record(&self, step: String) -> Result<(), String> {
        self.steps.lock().unwrap().push(step.clone());
        if self.failing.iter().any(|failing| *failing == step) {
            return Err(format!("{step} broke"));
        }
        Ok(())
    }

    fn steps(&self) -> Vec<String> {
        self.steps.lock().unwrap().clone()
    }
}

impl Host for FakeHost {
    async fn prepare(&self) -> Result<(), String> {
        self.record("prepare".into())
    }
    async fn stop(&self) -> Result<(), String> {
        self.record("stop".into())
    }
    async fn backup(&self) -> Result<(), String> {
        self.record("backup".into())
    }
    async fn activate(&self) -> Result<(), String> {
        self.record("activate".into())
    }
    async fn migrate(&self) -> Result<(), String> {
        self.record("migrate".into())
    }
    async fn start(&self) -> Result<(), String> {
        self.record("start".into())
    }
    async fn healthy(&self, version: &str, _since: i64) -> Result<(), String> {
        self.record(format!("healthy {version}"))
    }
    async fn restore(&self, database: bool) -> Result<(), String> {
        self.record(format!("restore database={database}"))
    }
}

async fn drive(host: &FakeHost, phase: Phase, backup_complete: bool, held: bool) -> (Store, Run) {
    let store = Store::new(update_dir());
    let mut run = Run::new("v1.0.0", "v1.1.0", "admin@example.com");
    run.phase = phase;
    run.backup_complete = backup_complete;
    store.begin(&run).unwrap();
    if held {
        store.hold(&run.id).unwrap();
    }
    runner::run(&store, host, &mut run).await.unwrap();
    let saved = store.current().unwrap();
    (store, saved)
}

#[tokio::test]
async fn a_healthy_release_is_committed_and_the_hold_lifted() {
    let host = FakeHost::default();
    let (store, run) = drive(&host, Phase::Queued, false, false).await;

    assert_eq!(run.phase, Phase::Completed);
    assert!(!store.is_held());
    assert_eq!(
        host.steps(),
        [
            "prepare",
            "stop",
            "backup",
            "activate",
            "migrate",
            "start",
            "healthy v1.1.0"
        ]
    );
}

#[tokio::test]
async fn a_failed_preflight_never_stops_the_panel() {
    let host = FakeHost::failing("prepare");
    let (store, run) = drive(&host, Phase::Queued, false, false).await;

    assert_eq!(run.phase, Phase::Failed);
    assert_eq!(run.error.as_deref(), Some("prepare broke"));
    assert_eq!(host.steps(), ["prepare"]);
    assert!(!store.is_held());
}

#[tokio::test]
async fn each_failed_cutover_step_rolls_back() {
    for (step, database) in [
        ("backup", false),
        ("activate", true),
        ("migrate", true),
        ("healthy v1.1.0", true),
    ] {
        let host = FakeHost::failing(step);
        let (store, run) = drive(&host, Phase::Queued, false, false).await;

        assert_eq!(run.phase, Phase::RolledBack, "{step}");
        assert!(!store.is_held(), "{step}");
        let steps = host.steps();
        assert_eq!(
            steps[steps.len() - 4..],
            [
                "stop".to_string(),
                format!("restore database={database}"),
                "start".to_string(),
                "healthy v1.0.0".to_string()
            ],
            "{step}"
        );
    }
}

#[tokio::test]
async fn hosts_are_not_left_waiting_when_the_panel_update_does_not_complete() {
    for step in ["prepare", "migrate"] {
        let store = Store::new(update_dir());
        let mut run = Run::new("v1.0.0", "v1.1.0", "admin@example.com");
        run.agents = vec![AgentOutcome {
            server_id: 1,
            name: "edge".into(),
            state: AgentState::Pending,
            detail: None,
        }];
        store.begin(&run).unwrap();

        runner::run(&store, &FakeHost::failing(step), &mut run).await.unwrap();

        let saved = store.current().unwrap();
        assert!(matches!(saved.agents[0].state, AgentState::Skipped), "{step}");
        assert!(saved.agents[0].detail.is_some(), "{step}");
    }
}

#[tokio::test]
async fn a_failed_rollback_is_reported_with_the_backup_location() {
    let host = FakeHost {
        failing: vec!["migrate", "healthy v1.0.0"],
        ..FakeHost::default()
    };
    let (store, run) = drive(&host, Phase::Queued, false, false).await;

    assert_eq!(run.phase, Phase::Failed);
    assert!(run.log.last().unwrap().message.contains("backup is kept"));
    assert!(!store.is_held());
}

#[tokio::test]
async fn a_restarted_updater_rolls_an_interrupted_cutover_back() {
    for phase in [Phase::Stopping, Phase::Migrating, Phase::Starting, Phase::RollingBack] {
        let host = FakeHost::default();
        let (_, run) = drive(&host, phase, true, true).await;

        assert_eq!(run.phase, Phase::RolledBack, "{phase:?}");
        assert_eq!(
            host.steps(),
            ["stop", "restore database=true", "start", "healthy v1.0.0"]
        );
    }
}

#[tokio::test]
async fn an_expired_hold_never_overwrites_the_database() {
    let host = FakeHost::default();
    let (_, run) = drive(&host, Phase::Starting, true, false).await;

    assert_eq!(run.phase, Phase::Failed);
    assert!(host.steps().is_empty());
}

#[tokio::test]
async fn finished_and_committed_runs_are_left_alone() {
    for phase in [Phase::Agents, Phase::Completed, Phase::RolledBack] {
        let host = FakeHost::default();
        let (_, run) = drive(&host, phase, true, false).await;

        assert_eq!(run.phase, phase);
        assert!(host.steps().is_empty());
    }
}

#[tokio::test]
async fn database_restore_keeps_the_replaced_database() {
    let dir = tempfile::tempdir().unwrap();
    let (live, backup, keep) = (
        dir.path().join("panel.sqlite"),
        dir.path().join("backup"),
        dir.path().join("failed"),
    );
    std::fs::write(&live, "before").unwrap();
    database::backup(&live, &backup).await.unwrap();
    std::fs::write(&live, "migrated").unwrap();
    std::fs::write(dir.path().join("panel.sqlite-wal"), "new pages").unwrap();

    for _ in 0..2 {
        database::restore(&live, &backup, &keep).await.unwrap();
        assert_eq!(std::fs::read_to_string(&live).unwrap(), "before");
        assert!(!dir.path().join("panel.sqlite-wal").exists());
    }
    assert_eq!(std::fs::read_to_string(keep.join("database")).unwrap(), "migrated");
    assert_eq!(std::fs::read_to_string(keep.join("database-wal")).unwrap(), "new pages");
}

#[test]
fn compose_labels_locate_the_panel_project() {
    let inspect = serde_json::json!({
        "Image": "sha256:abc",
        "Mounts": [{ "Destination": "/app/storage", "Name": "openoxide_storage" }],
        "Config": { "Labels": {
            "com.docker.compose.project": "openoxide",
            "com.docker.compose.project.working_dir": "/root/openoxide",
            "com.docker.compose.project.config_files": "/root/openoxide/compose.yml",
        }},
    });
    let panel = PanelContainer::parse(&inspect).unwrap();
    assert_eq!(panel.storage, "openoxide_storage");
    assert_eq!(panel.compose_files, ["/root/openoxide/compose.yml"]);

    assert!(PanelContainer::parse(&serde_json::json!({ "Image": "sha256:abc" })).is_err());
}

#[test]
fn the_binary_updater_runs_in_its_own_restartable_unit() {
    let unit = system_update::updater_unit(std::path::Path::new("/opt/openoxide"), "/opt/u/updater", "1-a");
    assert!(unit.contains("ExecStart=/opt/u/updater update:run 1-a"));
    assert!(unit.contains("Restart=on-failure"));
    assert!(unit.contains("EnvironmentFile=/opt/openoxide/.env"));
}

async fn admin_and_member() -> laravel::Result<(User, User)> {
    let admin = User::factory().create().await?;
    let member = User::factory().create().await?;
    Ok((admin, member))
}

#[laravel::test(app = update_app)]
async fn members_see_versions_but_cannot_check_or_update(app: Application) -> laravel::Result<()> {
    let (_admin, member) = admin_and_member().await?;
    let _http = client::fake().with("updates.test/*", signed(&manifest("v99.0.0")));
    release::refresh().await?;
    let store = app::services::update::store();
    store
        .begin(&Run::new("v0.1.0", "v99.0.0", "admin@example.com"))
        .unwrap();

    app.get("/system/updates")
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_json_path("update_available", true)
        .assert_json_path("latest", "v99.0.0")
        .assert_json_path("can_update", false)
        .assert_json_path("run", serde_json::Value::Null);
    app.post("/system/update-checks")
        .acting_as(&member)
        .await
        .assert_forbidden();
    app.post("/system/updates")
        .acting_as(&member)
        .json(serde_json::json!({ "version": "v99.0.0" }))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = update_app)]
async fn the_admin_checks_and_sees_the_changelog(app: Application) -> laravel::Result<()> {
    let (admin, _member) = admin_and_member().await?;
    let http = client::fake().with("updates.test/*", signed(&manifest("v99.0.0")));

    app.post("/system/update-checks")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("can_update", true)
        .assert_json_path("notes", "Faster deploys.");
    http.assert_sent_count(1);
    Ok(())
}

#[laravel::test(app = update_app)]
async fn an_unverifiable_feed_offers_nothing(app: Application) -> laravel::Result<()> {
    let (admin, _member) = admin_and_member().await?;
    let _http = client::fake().with("updates.test/*", "not a signed manifest");

    app.post("/system/update-checks")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_json_path("update_available", false)
        .assert_json_path("can_update", false)
        .assert_json_path("latest", serde_json::Value::Null);
    app.post("/system/updates")
        .acting_as(&admin)
        .json(serde_json::json!({ "version": "v99.0.0" }))
        .await
        .assert_status(422);
    assert!(app::services::update::store().current().is_none());
    Ok(())
}

#[laravel::test(app = update_app)]
async fn starting_refuses_a_concurrent_run_and_a_changed_release(app: Application) -> laravel::Result<()> {
    let (admin, _member) = admin_and_member().await?;
    let _http = client::fake().with("updates.test/*", signed(&manifest("v99.0.0")));
    let start = |version: &str| {
        app.post("/system/updates")
            .acting_as(&admin)
            .json(serde_json::json!({ "version": version }))
    };

    start("v98.0.0").await.assert_status(409);

    let store = app::services::update::store();
    store
        .begin(&Run::new("v0.1.0", "v99.0.0", "admin@example.com"))
        .unwrap();
    start("v99.0.0").await.assert_status(409);
    Ok(())
}

#[laravel::test(app = update_app)]
async fn a_launch_failure_is_recorded_and_leaves_the_panel_writable(app: Application) -> laravel::Result<()> {
    let (admin, _member) = admin_and_member().await?;
    // No artifact for this architecture, so nothing can be launched.
    let _http = client::fake().with("updates.test/*", signed(&manifest("v99.0.0")));

    app.post("/system/updates")
        .acting_as(&admin)
        .json(serde_json::json!({ "version": "v99.0.0" }))
        .await
        .assert_status(500);

    let store = app::services::update::store();
    assert_eq!(store.current().unwrap().phase, Phase::Failed);
    assert!(!store.is_held());
    Ok(())
}

#[laravel::test(app = update_app)]
async fn writes_wait_while_a_new_version_is_unproven(app: Application) -> laravel::Result<()> {
    let (admin, _member) = admin_and_member().await?;
    let store = app::services::update::store();
    store.hold("1-a").unwrap();

    app.post("/logout")
        .acting_as(&admin)
        .await
        .assert_status(503)
        .assert_header("retry-after", "15");
    app.post("/api/v1/anything").await.assert_status(503);
    app.get("/system/updates").acting_as(&admin).await.assert_ok();
    app.get("/up").await.assert_ok();

    store.hold_until("1-a", unix_now() - 1).unwrap();
    app.post("/logout").acting_as(&admin).await.assert_redirect();
    Ok(())
}

#[laravel::test(app = update_app)]
async fn every_page_shares_the_version_for_the_sidebar(app: Application) -> laravel::Result<()> {
    let (admin, _member) = admin_and_member().await?;
    let _http = client::fake().with("updates.test/*", signed(&manifest("v99.0.0")));
    release::refresh().await?;

    app.get("/projects")
        .acting_as(&admin)
        .await
        .assert_inertia()
        .equals("appVersion.latest", "v99.0.0")
        .equals("appVersion.updateAvailable", true);
    Ok(())
}

#[laravel::test(app = update_app)]
async fn each_connected_agent_gets_its_own_outcome(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let root = tempfile::tempdir()?;
    let staged = root.path().join("storage/app/agent/x86_64");
    std::fs::create_dir_all(&staged)?;
    std::fs::write(staged.join("openoxide-host"), b"\x7fELF-next")?;

    let mut run = Run::new("v1.0.0", "v1.1.0", "admin@example.com");
    run.phase = Phase::Agents;
    for (name, arch) in [("unknown", None), ("arm", Some("aarch64")), ("keyless", Some("x86_64"))] {
        let server = create!(Server {
            user_id: user.id,
            name: name,
            host: "10.0.0.9",
            agent_status: AgentStatus::Connected,
            agent_arch: arch.map(str::to_string),
        })
        .await?;
        run.agents.push(AgentOutcome {
            server_id: server.id,
            name: name.into(),
            state: AgentState::Pending,
            detail: None,
        });
    }
    run.agents.push(AgentOutcome {
        server_id: 999_999,
        name: "deleted".into(),
        state: AgentState::Updated,
        detail: None,
    });
    let store = app::services::update::store();
    store.begin(&run).unwrap();

    system_update::update_agents(&store, root.path()).await?;

    let run = store.current().unwrap();
    assert_eq!(run.phase, Phase::Completed);
    let outcomes: Vec<(&str, AgentState)> = run.agents.iter().map(|a| (a.name.as_str(), a.state)).collect();
    assert_eq!(
        outcomes,
        [
            ("unknown", AgentState::Skipped),
            ("arm", AgentState::Skipped),
            ("keyless", AgentState::Skipped),
            ("deleted", AgentState::Updated),
        ]
    );
    assert!(run.agents[1].detail.as_deref().unwrap().contains("aarch64"));
    assert!(run.agents[2].detail.as_deref().unwrap().contains("SSH key"));

    let release = app::services::agent::releases::latest_for("x86_64").await?.unwrap();
    laravel::storage::disk(&release.disk)?
        .delete(&release.storage_path)
        .await?;
    Ok(())
}

#[tokio::test]
async fn the_docker_updater_container_gets_the_socket_storage_and_compose_project() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let (docker, calls) = (dir.path().join("docker"), dir.path().join("calls"));
    std::fs::write(&docker, format!("#!/bin/sh\necho \"$@\" >> {}\n", calls.display())).unwrap();
    std::fs::set_permissions(&docker, std::fs::Permissions::from_mode(0o755)).unwrap();
    let panel = PanelContainer {
        image: "sha256:abc".into(),
        storage: "openoxide_storage".into(),
        project: "openoxide".into(),
        compose_dir: "/root/openoxide".into(),
        compose_files: vec!["/root/openoxide/compose.yml".into()],
    };

    // A key supplied through the environment must reach the sidecar, or it cannot verify anything.
    let environment = system_update::updater_environment(&Update {
        feed: "https://updates.test/release.jwt".into(),
        public_key: Some(PUBLIC_KEY.into()),
        dir: "storage/app/updates".into(),
        mode: None,
        service: "openoxide".into(),
    });
    system_update::run_updater_container(
        &os::docker::DockerCli::with_executable(&docker),
        &panel,
        "1-a",
        &environment,
    )
    .await
    .unwrap();

    let calls = std::fs::read_to_string(calls).unwrap();
    let run = calls.lines().last().unwrap();
    assert!(run.starts_with("container run"), "{run}");
    for expected in [
        "--detach",
        "--name openoxide-update",
        "--restart on-failure:5",
        "/var/run/docker.sock:/var/run/docker.sock",
        "openoxide_storage:/app/storage",
        "--env OPENOXIDE_UPDATE_DIR=storage/app/updates",
        &format!("--env OPENOXIDE_UPDATE_PUBLIC_KEY={PUBLIC_KEY}"),
        "/root/openoxide:/root/openoxide",
    ] {
        assert!(run.contains(expected), "{expected} missing from {run}");
    }
    assert!(run.ends_with("sha256:abc update:run 1-a"), "{run}");
}
