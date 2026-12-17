//! Swarm installs: the panel is the `openoxide-panel` stack. The updater rolls the panel service to
//! the image the signed manifest names. The stack updates stop-first, so the old task releases the
//! SQLite file before the new one boots and migrates; Swarm rolls back a task that never turns healthy.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use os::docker::DockerCli;

use super::database;
use super::journal::Store;
use super::runner::Host;
use crate::services::swarm_stacks::PANEL_SERVICE;

pub struct SwarmHost {
    pub docker: DockerCli,
    pub store: Store,
    pub run_dir: PathBuf,
    /// The SQLite file on the panel's storage volume.
    pub database: PathBuf,
    pub image: String,
    pub current_image: String,
    pub from_version: String,
    pub to_version: String,
    pub health_timeout: Duration,
    /// The image the next [`Host::start`] rolls the service to: the release, or after a failed
    /// update the one that was running.
    pub desired: Mutex<String>,
}

impl SwarmHost {
    pub fn new(host: SwarmHostSettings) -> Self {
        let desired = Mutex::new(host.current_image.clone());
        Self {
            docker: host.docker,
            store: host.store,
            run_dir: host.run_dir,
            database: host.database,
            image: host.image,
            current_image: host.current_image,
            from_version: host.from_version,
            to_version: host.to_version,
            health_timeout: host.health_timeout,
            desired,
        }
    }

    fn backup_dir(&self) -> PathBuf {
        self.run_dir.join("backup")
    }
}

pub struct SwarmHostSettings {
    pub docker: DockerCli,
    pub store: Store,
    pub run_dir: PathBuf,
    /// The SQLite file on the panel's storage volume.
    pub database: PathBuf,
    pub image: String,
    pub current_image: String,
    pub from_version: String,
    pub to_version: String,
    pub health_timeout: Duration,
}

impl Host for SwarmHost {
    async fn prepare(&self) -> Result<(), String> {
        let content_addressed = self.image.starts_with("sha256:") || self.image.contains("@sha256:");
        if !content_addressed {
            return Err("The release does not name an image by digest.".into());
        }
        self.docker
            .services()
            .inspect(PANEL_SERVICE)
            .await
            .map_err(|e| format!("The panel service {PANEL_SERVICE} was not found: {e}"))?;
        if self.docker.images().inspect(&self.image).await.is_err() {
            self.docker
                .images()
                .pull(self.image.as_str())
                .pull()
                .await
                .map_err(|e| format!("Could not pull {}: {e}", self.image))?;
        }
        Ok(())
    }

    /// Swarm replaces tasks itself; nothing is stopped ahead of the update.
    async fn stop(&self) -> Result<(), String> {
        Ok(())
    }

    async fn backup(&self) -> Result<(), String> {
        database::backup(&self.database, &self.backup_dir().join("database")).await
    }

    async fn activate(&self) -> Result<(), String> {
        *self.desired.lock().map_err(|e| e.to_string())? = self.image.clone();
        Ok(())
    }

    /// The new task migrates when it boots, after the old one has released the database.
    async fn migrate(&self) -> Result<(), String> {
        Ok(())
    }

    async fn start(&self) -> Result<(), String> {
        let image = self.desired.lock().map_err(|e| e.to_string())?.clone();
        // `service update` waits for convergence and rolls the service back itself on a failed task.
        let update = self.docker.services().update(PANEL_SERVICE).image(&image).run();
        tokio::time::timeout(self.health_timeout, update)
            .await
            .map_err(|_| "The panel service did not converge in time.".to_string())?
            .map(drop)
            .map_err(|e| format!("The panel service did not converge: {e}"))
    }

    async fn healthy(&self, version: &str, since: i64) -> Result<(), String> {
        let booted = self
            .store
            .running()
            .is_some_and(|running| running.version == version && running.started_at >= since);
        booted
            .then_some(())
            .ok_or_else(|| format!("The running panel does not report {version}."))
    }

    async fn restore(&self, database: bool) -> Result<(), String> {
        *self.desired.lock().map_err(|e| e.to_string())? = self.current_image.clone();
        if !database {
            return Ok(());
        }
        let backup = self.backup_dir();
        database::restore(
            &self.database,
            &backup.join("database"),
            &backup.join("failed-database"),
        )
        .await
    }
}
