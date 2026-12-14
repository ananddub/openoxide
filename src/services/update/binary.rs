//! Binary installs: swap the release files in the install directory around a service restart.

use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::http::client;
use laravel::time::ToSpan;
use os::OsCli;
use os::archive::tar::TarCompression;
use os::exec::{CommandExecutor, LocalExecutor};

use super::database::{self, text};
use super::journal::Store;
use super::release::{Artifact, hex_sha256};
use super::runner::Host;

/// What a release owns in the install directory; `.env` and the rest of `storage` are never touched.
const ITEMS: [&str; 6] = [
    "openoxide-laravel",
    "public",
    "resources",
    "database",
    "VERSION",
    "storage/app/agent",
];
const EXECUTABLE: &str = "openoxide-laravel";

/// How the panel service is controlled.
pub trait Service: Send + Sync {
    fn stop(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn start(&self) -> impl Future<Output = Result<(), String>> + Send;
    fn migrate(&self) -> impl Future<Output = Result<(), String>> + Send;
}

pub struct Systemd {
    pub unit: String,
    pub install: PathBuf,
}

impl Service for Systemd {
    async fn stop(&self) -> Result<(), String> {
        let executor = CommandExecutor::Local(LocalExecutor::new());
        OsCli::new(&executor)
            .service(self.unit.as_str())
            .stop()
            .run()
            .await
            .map(drop)
            .map_err(|e| format!("Could not stop {}: {e}", self.unit))
    }

    async fn start(&self) -> Result<(), String> {
        let executor = CommandExecutor::Local(LocalExecutor::new());
        OsCli::new(&executor)
            .service(self.unit.as_str())
            .start()
            .run()
            .await
            .map(drop)
            .map_err(|e| format!("Could not start {}: {e}", self.unit))
    }

    async fn migrate(&self) -> Result<(), String> {
        let executor = LocalExecutor::new();
        let binary = self.install.join(EXECUTABLE);
        executor
            .run(text(&binary)?, ["migrate", "--force"])
            .await
            .map(drop)
            .map_err(|e| format!("Migration failed: {e}"))
    }
}

pub struct BinaryHost<S> {
    pub store: Store,
    pub run_dir: PathBuf,
    pub install: PathBuf,
    pub database: PathBuf,
    pub artifact: Artifact,
    pub arch: String,
    pub version: String,
    /// The panel's local health endpoint.
    pub health_url: String,
    pub health_timeout: Duration,
    pub service: S,
}

impl<S: Service> BinaryHost<S> {
    fn staged(&self) -> PathBuf {
        self.run_dir
            .join("staged")
            .join(format!("openoxide-linux-{}", self.arch))
    }

    fn previous(&self) -> PathBuf {
        self.run_dir.join("backup").join("release")
    }

    async fn download(&self, archive: &Path) -> Result<(), String> {
        let response = client::get(&self.artifact.url)
            .timeout(10.minutes())
            .await
            .map_err(|e| format!("Download failed: {e}"))?;
        if !response.successful() {
            return Err(format!("Download failed with {}.", response.status()));
        }
        let bytes = response.bytes();
        if bytes.len() as u64 != self.artifact.size || hex_sha256(bytes) != self.artifact.sha256 {
            return Err("The downloaded release does not match its signed checksum.".into());
        }
        tokio::fs::write(archive, bytes).await.map_err(|e| e.to_string())
    }
}

impl<S: Service> Host for BinaryHost<S> {
    async fn prepare(&self) -> Result<(), String> {
        if ITEMS
            .iter()
            .any(|item| self.database.starts_with(self.install.join(item)))
        {
            return Err("The database is inside a directory the release replaces; move it under storage.".into());
        }
        let executor = CommandExecutor::Local(LocalExecutor::new());
        let cli = OsCli::new(&executor);
        let staging = self.run_dir.join("staged");
        cli.dir(text(&staging)?)
            .delete()
            .run()
            .await
            .map_err(|e| e.to_string())?;
        cli.dir(text(&staging)?)
            .create()
            .run()
            .await
            .map_err(|e| e.to_string())?;

        let archive = self.run_dir.join("release.tar.gz");
        self.download(&archive).await?;
        cli.archive(text(&archive)?)
            .tar()
            .compression(TarCompression::Gzip)
            .extract_to(text(&staging)?)
            .no_same_owner()
            .run()
            .await
            .map_err(|e| format!("Could not unpack the release: {e}"))?;

        let staged = self.staged();
        let version = tokio::fs::read_to_string(staged.join("VERSION"))
            .await
            .unwrap_or_default();
        if version.trim() != self.version || !staged.join(EXECUTABLE).is_file() {
            return Err(format!("The archive is not a {} release.", self.version));
        }
        // Catches a wrong architecture or missing libraries while the old panel still serves.
        executor
            .run(text(&staged.join(EXECUTABLE))?, ["list"])
            .await
            .map(drop)
            .map_err(|e| format!("The new binary does not run on this server: {e}"))
    }

    async fn stop(&self) -> Result<(), String> {
        self.service.stop().await
    }

    async fn backup(&self) -> Result<(), String> {
        database::backup(&self.database, &self.run_dir.join("backup").join("database")).await
    }

    async fn activate(&self) -> Result<(), String> {
        let executor = CommandExecutor::Local(LocalExecutor::new());
        let cli = OsCli::new(&executor);

        for item in ITEMS {
            let (new, live, old) = (
                self.staged().join(item),
                self.install.join(item),
                self.previous().join(item),
            );
            if !new.exists() {
                continue;
            }
            if live.exists() && !old.exists() {
                move_item(&cli, &live, &old).await?;
            }
            remove(&cli, &live).await?;
            move_item(&cli, &new, &live).await?;
        }
        Ok(())
    }

    async fn migrate(&self) -> Result<(), String> {
        self.service.migrate().await
    }

    async fn start(&self) -> Result<(), String> {
        self.service.start().await
    }

    async fn healthy(&self, version: &str, since: i64) -> Result<(), String> {
        let deadline = tokio::time::Instant::now() + self.health_timeout;
        loop {
            let booted = self
                .store
                .running()
                .is_some_and(|running| running.version == version && running.started_at >= since);
            if booted
                && client::get(&self.health_url)
                    .timeout(5.seconds())
                    .await
                    .is_ok_and(|response| response.successful())
            {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err(format!(
                    "{version} was not healthy within {}s.",
                    self.health_timeout.as_secs()
                ));
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn restore(&self, database: bool) -> Result<(), String> {
        let executor = CommandExecutor::Local(LocalExecutor::new());
        let cli = OsCli::new(&executor);

        for item in ITEMS {
            let (live, old) = (self.install.join(item), self.previous().join(item));
            if old.exists() {
                remove(&cli, &live).await?;
                move_item(&cli, &old, &live).await?;
            }
        }
        if database {
            let backup = self.run_dir.join("backup");
            database::restore(
                &self.database,
                &backup.join("database"),
                &backup.join("failed-database"),
            )
            .await?;
        }
        Ok(())
    }
}

async fn move_item(cli: &OsCli<'_>, from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        cli.dir(text(parent)?).create().run().await.map_err(|e| e.to_string())?;
    }
    cli.file(text(from)?)
        .move_to(text(to)?)
        .execute()
        .await
        .map(drop)
        .map_err(|e| e.to_string())
}

async fn remove(cli: &OsCli<'_>, path: &Path) -> Result<(), String> {
    if path.exists() {
        cli.dir(text(path)?).delete().run().await.map_err(|e| e.to_string())?;
    }
    Ok(())
}
