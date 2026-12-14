//! A binary-mode update against the real panel binary in a throwaway install directory: the panel is
//! stopped, swapped, migrated, restarted and checked for real. Only systemd is replaced, by a process
//! supervisor. Needs `curl`, `tar`, `sqlite3` and built assets (`npm run build`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::services::update::binary::{BinaryHost, Service};
use app::services::update::release::{Artifact, hex_sha256};
use app::services::update::runner::{self, Host};
use app::services::update::{Phase, Run, Store};
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const PANEL: &str = env!("CARGO_BIN_EXE_openoxide-laravel");
const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// The test's own application only provides the HTTP client the updater downloads with.
fn updater_app() -> Application {
    app::testing::configure()
        .with_envs([("DB_CONNECTION", "sqlite"), ("DATABASE_URL", "sqlite::memory:")])
        .create()
}

/// The installed executable, which runs the real panel after `before` had its say.
fn wrapper(before: &str) -> String {
    format!("#!/bin/sh\n{before}\nexec {PANEL} \"$@\"\n")
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn write_release(dir: &Path, version: &str, before: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("openoxide-laravel"), wrapper(before)).unwrap();
    run_ok(Command::new("chmod").arg("755").arg(dir.join("openoxide-laravel")));
    std::fs::write(dir.join("VERSION"), format!("{version}\n")).unwrap();
    for item in ["public", "resources", "database"] {
        run_ok(
            Command::new("cp")
                .arg("-r")
                .arg(Path::new(ROOT).join(item))
                .arg(dir.join(item)),
        );
    }
    // A local development database must never travel with a release.
    for entry in std::fs::read_dir(dir.join("database")).unwrap().flatten() {
        if entry.file_name().to_string_lossy().contains(".sqlite") {
            std::fs::remove_file(entry.path()).unwrap();
        }
    }
}

fn run_ok(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Stands in for systemd: one `serve:all` process per start, stopped with SIGTERM.
#[derive(Clone)]
struct Processes {
    install: PathBuf,
    env: Vec<(String, String)>,
    child: Arc<Mutex<Option<tokio::process::Child>>>,
    /// The status a write got from the freshly started panel while it was still unproven.
    write_while_unproven: Arc<Mutex<Option<String>>>,
    probe: Option<String>,
}

impl Processes {
    fn command(&self, args: &[&str]) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(self.install.join("openoxide-laravel"));
        command
            .args(args)
            .current_dir(&self.install)
            .env_clear()
            .envs(self.env.iter().cloned())
            .stdin(Stdio::null())
            .kill_on_drop(true);
        command
    }

    fn pid(&self) -> Option<u32> {
        self.child.lock().unwrap().as_ref().and_then(|child| child.id())
    }
}

impl Service for Processes {
    async fn stop(&self) -> Result<(), String> {
        let child = self.child.lock().unwrap().take();
        if let Some(mut child) = child {
            if let Some(pid) = child.id() {
                run_ok(Command::new("kill").arg("-TERM").arg(pid.to_string()));
            }
            if tokio::time::timeout(Duration::from_secs(20), child.wait())
                .await
                .is_err()
            {
                child.kill().await.map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    async fn start(&self) -> Result<(), String> {
        let log = std::fs::File::options()
            .create(true)
            .append(true)
            .open(self.install.join("panel.log"))
            .map_err(|e| e.to_string())?;
        let child = self
            .command(&["serve:all"])
            .stdout(log.try_clone().map_err(|e| e.to_string())?)
            .stderr(log)
            .spawn()
            .map_err(|e| e.to_string())?;
        *self.child.lock().unwrap() = Some(child);

        if let Some(base) = &self.probe {
            for _ in 0..100 {
                let status = post_status(&format!("{base}/webhooks/github"));
                if status != "000" {
                    *self.write_while_unproven.lock().unwrap() = Some(status);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        Ok(())
    }

    async fn migrate(&self) -> Result<(), String> {
        let output = self
            .command(&["migrate", "--force"])
            .output()
            .await
            .map_err(|e| e.to_string())?;
        output
            .status
            .success()
            .then_some(())
            .ok_or_else(|| format!("Migration failed: {}", String::from_utf8_lossy(&output.stderr)))
    }
}

fn post_status(url: &str) -> String {
    let output = Command::new("curl")
        .args([
            "-s",
            "-o",
            "/dev/null",
            "-w",
            "%{http_code}",
            "-m",
            "2",
            "-X",
            "POST",
            url,
        ])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A browser: `curl` with a cookie jar that echoes the XSRF cookie back.
struct Browser {
    jar: PathBuf,
    base: String,
}

impl Browser {
    fn request(&self, method: &str, path: &str, fields: &[(&str, &str)]) -> (String, String) {
        let token = std::fs::read_to_string(&self.jar)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split_once("XSRF-TOKEN\t").map(|(_, value)| value.to_string()))
            .next_back()
            .map(|value| urlencoding::decode(&value).unwrap().into_owned())
            .unwrap_or_default();
        let mut curl = Command::new("curl");
        curl.args(["-s", "-m", "20", "-w", "\n%{http_code}", "-X", method])
            .arg("-b")
            .arg(&self.jar)
            .arg("-c")
            .arg(&self.jar)
            .args(["-H", &format!("X-XSRF-TOKEN: {token}")]);
        for (name, value) in fields {
            curl.args(["--data-urlencode", &format!("{name}={value}")]);
        }
        curl.arg(format!("{}{path}", self.base));
        let out = run_ok(&mut curl);
        let (body, status) = out.rsplit_once('\n').unwrap();
        (status.to_string(), body.to_string())
    }

    fn state(&self) -> serde_json::Value {
        let (status, body) = self.request("GET", "/system/updates", &[]);
        assert_eq!(status, "200", "{body}");
        serde_json::from_str(&body).unwrap()
    }
}

/// Serves one file to any request, as the release download would.
async fn serve_file(bytes: Vec<u8>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/release.tar.gz", listener.local_addr().unwrap());
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request).await;
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                bytes.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            let _ = stream.write_all(&bytes).await;
        }
    });
    url
}

struct Sandbox {
    dir: tempfile::TempDir,
    store: Store,
    processes: Processes,
    base: String,
    browser: Browser,
}

impl Sandbox {
    /// A running v1.0.0 install with one registered account.
    async fn boot() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let install = dir.path().join("install");
        write_release(&install, "v1.0.0", "");
        std::fs::create_dir_all(install.join("storage/logs")).unwrap();
        std::fs::File::create(install.join("storage/database.sqlite")).unwrap();

        let port = free_port();
        let base = format!("http://127.0.0.1:{port}");
        let updates = install.join("storage/app/updates");
        let env = [
            ("PATH", std::env::var("PATH").unwrap()),
            ("APP_ENV", "production".into()),
            ("APP_KEY", "base64:MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTIzNDU2Nzg5MDE=".into()),
            ("APP_URL", base.clone()),
            ("DB_CONNECTION", "sqlite".into()),
            (
                "DATABASE_URL",
                format!("sqlite://{}", install.join("storage/database.sqlite").display()),
            ),
            ("SESSION_DRIVER", "database".into()),
            ("CACHE_STORE", "database".into()),
            ("QUEUE_CONNECTION", "database".into()),
            ("BROADCAST_CONNECTION", "log".into()),
            ("SERVER_HOST", "127.0.0.1".into()),
            ("SERVER_PORT", port.to_string()),
            ("OPENOXIDE_UPDATE_DIR", updates.to_string_lossy().into_owned()),
            ("OPENOXIDE_CURRENT_HOST_OWNER_ID", "1".into()),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .to_vec();
        let processes = Processes {
            install: install.clone(),
            env,
            child: Arc::default(),
            write_while_unproven: Arc::default(),
            probe: None,
        };
        processes.migrate().await.unwrap();
        processes.start().await.unwrap();
        for _ in 0..100 {
            if post_status(&format!("{base}/webhooks/github")) != "000" {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        let browser = Browser {
            jar: dir.path().join("cookies"),
            base: base.clone(),
        };
        browser.request("GET", "/register", &[]);
        let (status, body) = browser.request(
            "POST",
            "/register",
            &[
                ("name", "Admin"),
                ("email", "admin@example.com"),
                ("password", "correct-horse-battery"),
                ("password_confirmation", "correct-horse-battery"),
            ],
        );
        assert_eq!(status, "302", "{body}");

        Self {
            store: Store::new(updates),
            dir,
            processes,
            base,
            browser,
        }
    }

    fn install(&self) -> PathBuf {
        self.dir.path().join("install")
    }

    fn database(&self) -> PathBuf {
        self.install().join("storage/database.sqlite")
    }

    fn accounts(&self) -> String {
        run_ok(
            Command::new("sqlite3")
                .arg(self.database())
                .arg("select email from users"),
        )
        .trim()
        .to_string()
    }

    /// Packages a v1.1.0 release and builds the host that installs it over the running panel.
    async fn host(&self, before: &str, run: &Run) -> BinaryHost<Processes> {
        let arch = std::env::consts::ARCH;
        let name = format!("openoxide-linux-{arch}");
        let package = self.dir.path().join("package");
        write_release(&package.join(&name), "v1.1.0", before);
        let archive = self.dir.path().join("release.tar.gz");
        run_ok(
            Command::new("tar")
                .arg("-C")
                .arg(&package)
                .arg("-czf")
                .arg(&archive)
                .arg(&name),
        );
        let bytes = std::fs::read(archive).unwrap();

        BinaryHost {
            store: self.store.clone(),
            run_dir: self.store.run_dir(&run.id),
            install: self.install(),
            database: self.database(),
            artifact: Artifact {
                sha256: hex_sha256(&bytes),
                size: bytes.len() as u64,
                url: serve_file(bytes).await,
            },
            arch: arch.into(),
            version: "v1.1.0".into(),
            health_url: format!("{}/up", self.base),
            health_timeout: Duration::from_secs(20),
            service: Processes {
                probe: Some(self.base.clone()),
                ..self.processes.clone()
            },
        }
    }

    fn begin(&self) -> Run {
        let run = Run::new("v1.0.0", "v1.1.0", "admin@example.com");
        self.store.begin(&run).unwrap();
        run
    }

    fn assert_serving(&self, version: &str) {
        let state = self.browser.state();
        assert_eq!(state["current"], version, "the signed-in session and panel survive");
        assert_eq!(self.accounts(), "admin@example.com");
        assert_eq!(self.store.running().unwrap().version, version);
        assert!(!self.store.is_held());
        assert_ne!(post_status(&format!("{}/webhooks/github", self.base)), "503");
    }
}

#[laravel::test(app = updater_app)]
async fn a_release_replaces_the_running_panel_and_keeps_its_data(_app: Application) -> laravel::Result<()> {
    let sandbox = Sandbox::boot().await;
    sandbox.assert_serving("v1.0.0");
    let old_pid = sandbox.processes.pid();
    let mut run = sandbox.begin();
    let host = sandbox.host("", &run).await;

    runner::run(&sandbox.store, &host, &mut run).await?;

    assert_eq!(run.phase, Phase::Completed, "{:?}", run.log);
    assert_ne!(sandbox.processes.pid(), old_pid);
    assert_eq!(
        host.service.write_while_unproven.lock().unwrap().as_deref(),
        Some("503")
    );
    // The browser polls this after reconnecting.
    assert_eq!(sandbox.browser.state()["run"]["phase"], "completed");
    sandbox.assert_serving("v1.1.0");
    sandbox.processes.stop().await.unwrap();
    Ok(())
}

#[laravel::test(app = updater_app)]
async fn a_release_that_will_not_boot_is_rolled_back(_app: Application) -> laravel::Result<()> {
    let sandbox = Sandbox::boot().await;
    let mut run = sandbox.begin();
    let host = sandbox.host(r#"[ "$1" != serve:all ] || exit 1"#, &run).await;

    runner::run(&sandbox.store, &host, &mut run).await?;

    assert_eq!(run.phase, Phase::RolledBack, "{:?}", run.log);
    assert!(run.error.as_deref().unwrap().contains("not healthy"));
    assert_eq!(sandbox.browser.state()["run"]["phase"], "rolled_back");
    sandbox.assert_serving("v1.0.0");
    sandbox.processes.stop().await.unwrap();
    Ok(())
}

#[laravel::test(app = updater_app)]
async fn a_migration_that_wrecks_the_database_restores_the_backup(_app: Application) -> laravel::Result<()> {
    let sandbox = Sandbox::boot().await;
    let mut run = sandbox.begin();
    let wreck = format!(
        r#"if [ "$1" = migrate ] && grep -q v1.1.0 VERSION; then sqlite3 '{}' 'drop table users'; exit 1; fi"#,
        sandbox.database().display()
    );
    let host = sandbox.host(&wreck, &run).await;

    runner::run(&sandbox.store, &host, &mut run).await?;

    assert_eq!(run.phase, Phase::RolledBack, "{:?}", run.log);
    assert!(run.error.as_deref().unwrap().contains("Migration failed"));
    sandbox.assert_serving("v1.0.0");
    let kept = sandbox.store.run_dir(&run.id).join("backup/failed-database/database");
    assert!(kept.is_file(), "the replaced database is preserved");
    sandbox.processes.stop().await.unwrap();
    Ok(())
}

#[laravel::test(app = updater_app)]
async fn a_tampered_download_never_stops_the_panel(_app: Application) -> laravel::Result<()> {
    let sandbox = Sandbox::boot().await;
    let pid = sandbox.processes.pid();
    let mut run = sandbox.begin();
    let mut host = sandbox.host("", &run).await;
    host.artifact.sha256 = hex_sha256(b"what was signed");

    runner::run(&sandbox.store, &host, &mut run).await?;

    assert_eq!(run.phase, Phase::Failed);
    assert!(run.error.as_deref().unwrap().contains("checksum"));
    assert_eq!(sandbox.processes.pid(), pid);
    sandbox.assert_serving("v1.0.0");
    sandbox.processes.stop().await.unwrap();
    Ok(())
}

#[laravel::test(app = updater_app)]
async fn an_updater_killed_mid_update_rolls_back_when_restarted(_app: Application) -> laravel::Result<()> {
    let sandbox = Sandbox::boot().await;
    let mut run = sandbox.begin();
    let host = sandbox.host("", &run).await;
    // Everything an updater does before dying between activation and migration.
    host.prepare().await.unwrap();
    sandbox.store.hold(&run.id)?;
    host.stop().await.unwrap();
    host.backup().await.unwrap();
    host.activate().await.unwrap();
    run.backup_complete = true;
    run.phase = Phase::Migrating;
    sandbox.store.save(&run)?;

    let mut resumed = sandbox.store.current().unwrap();
    runner::run(&sandbox.store, &host, &mut resumed).await?;

    assert_eq!(resumed.phase, Phase::RolledBack, "{:?}", resumed.log);
    sandbox.assert_serving("v1.0.0");
    sandbox.processes.stop().await.unwrap();
    Ok(())
}
