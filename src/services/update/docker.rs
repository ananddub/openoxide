//! Docker installs: the updater runs in its own container and re-creates the panel service with
//! Docker Compose, pinned to the image the signed manifest names.

use std::path::{Path, PathBuf};
use std::time::Duration;

use os::OsCli;
use os::docker::DockerCli;
use os::exec::{CommandExecutor, LocalExecutor};

use super::database::{self, text};
use super::journal::Store;
use super::runner::Host;

const SERVICE: &str = "panel";
/// Local-only tags, so no registry push can change what a restart runs. `install.sh` drops them.
const MANAGED_IMAGE: &str = "openoxide-managed";
const IMAGE_VARIABLE: &str = "OPENOXIDE_IMAGE=";

pub struct DockerHost {
    pub docker: DockerCli,
    pub store: Store,
    pub run_dir: PathBuf,
    pub compose_files: Vec<String>,
    pub project: String,
    /// The compose project's `.env`.
    pub env_file: PathBuf,
    pub database: PathBuf,
    pub image: String,
    pub current_image: String,
    pub from_version: String,
    pub to_version: String,
    pub health_timeout: Duration,
}

macro_rules! compose {
    ($host:ident, $builder:expr) => {{
        let mut builder = $builder.project($host.project.as_str());
        for file in &$host.compose_files {
            builder = builder.file(file.as_str());
        }
        builder
    }};
}

impl DockerHost {
    fn target_tag(&self) -> String {
        format!("{MANAGED_IMAGE}:{}", self.to_version)
    }

    fn rollback_tag(&self) -> String {
        format!("{MANAGED_IMAGE}:rollback-{}", self.from_version)
    }

    fn env_backup(&self) -> PathBuf {
        self.run_dir.join("backup").join("compose.env")
    }

    /// Rewrites the pinned image, leaving every other setting as the operator had it.
    async fn pin(&self, image: &str) -> Result<(), String> {
        let saved = tokio::fs::read_to_string(self.env_backup())
            .await
            .map_err(|e| format!("Could not read the saved compose environment: {e}"))?;
        let mut lines: Vec<&str> = saved.lines().filter(|line| !line.starts_with(IMAGE_VARIABLE)).collect();
        let pinned = format!("{IMAGE_VARIABLE}{image}");
        lines.push(&pinned);
        write_file(&self.env_file, &format!("{}\n", lines.join("\n"))).await
    }

    async fn tag(&self, source: &str, target: &str) -> Result<(), String> {
        self.docker
            .images()
            .tag(source, target)
            .run()
            .await
            .map(drop)
            .map_err(|e| format!("Could not tag {source}: {e}"))
    }
}

impl Host for DockerHost {
    async fn prepare(&self) -> Result<(), String> {
        let content_addressed = self.image.starts_with("sha256:") || self.image.contains("@sha256:");
        if !content_addressed {
            return Err("The release does not name an image by digest.".into());
        }
        if self.docker.images().inspect(&self.image).await.is_err() {
            self.docker
                .images()
                .pull(self.image.as_str())
                .pull()
                .await
                .map_err(|e| format!("Could not pull {}: {e}", self.image))?;
        }
        self.tag(&self.image, &self.target_tag()).await?;
        self.tag(&self.current_image, &self.rollback_tag()).await?;

        let settings = tokio::fs::read_to_string(&self.env_file)
            .await
            .map_err(|e| format!("Could not read {}: {e}", self.env_file.display()))?;
        let backup = self.env_backup();
        let executor = CommandExecutor::Local(LocalExecutor::new());
        if let Some(parent) = backup.parent() {
            OsCli::new(&executor)
                .dir(text(parent)?)
                .create()
                .run()
                .await
                .map_err(|e| e.to_string())?;
        }
        write_file(&backup, &settings).await
    }

    async fn stop(&self) -> Result<(), String> {
        let compose = self.docker.compose();
        compose!(self, compose.stop().service(SERVICE))
            .run()
            .await
            .map(drop)
            .map_err(|e| format!("Could not stop the panel: {e}"))
    }

    async fn backup(&self) -> Result<(), String> {
        database::backup(&self.database, &self.run_dir.join("backup").join("database")).await
    }

    async fn activate(&self) -> Result<(), String> {
        self.pin(&self.target_tag()).await
    }

    async fn migrate(&self) -> Result<(), String> {
        let compose = self.docker.compose();
        compose!(self, compose.run(SERVICE).rm())
            .run(["migrate", "--force"])
            .await
            .map(drop)
            .map_err(|e| format!("Migration failed: {e}"))
    }

    async fn start(&self) -> Result<(), String> {
        let compose = self.docker.compose();
        let up = compose!(self, compose.up().detach().no_build().wait().service(SERVICE)).run();
        // `--wait` has no deadline of its own for a container that keeps restarting.
        tokio::time::timeout(self.health_timeout, up)
            .await
            .map_err(|_| "The panel did not become healthy in time.".to_string())?
            .map(drop)
            .map_err(|e| format!("The panel did not become healthy: {e}"))
    }

    async fn healthy(&self, version: &str, since: i64) -> Result<(), String> {
        // `up --wait` already passed the container's health check; this proves which version booted.
        let booted = self
            .store
            .running()
            .is_some_and(|running| running.version == version && running.started_at >= since);
        booted
            .then_some(())
            .ok_or_else(|| format!("The running panel does not report {version}."))
    }

    async fn restore(&self, database: bool) -> Result<(), String> {
        if self.env_backup().is_file() {
            self.pin(&self.rollback_tag()).await?;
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

/// Written in place, so the file keeps the owner who installed the panel.
async fn write_file(path: &Path, content: &str) -> Result<(), String> {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    OsCli::new(&executor)
        .file(text(path)?)
        .write_stdin()
        .private()
        .execute(content)
        .await
        .map_err(|e| format!("Could not write {}: {e}", path.display()))
}
