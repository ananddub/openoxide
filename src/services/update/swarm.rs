//! Swarm installs: the panel is the `openoxide-panel` stack. The updater rolls the panel service to
//! the image the signed manifest names; Swarm's own update order (start-first with Postgres,
//! stop-first with SQLite) keeps the old task serving until the new one is healthy.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use os::OsCli;
use os::docker::DockerCli;
use os::docker::query::filter::{ContainerFilter, TaskDesiredState, TaskFilter};
use os::exec::{CommandExecutor, LocalExecutor};

use super::database::{self, text};
use super::journal::Store;
use super::runner::Host;
use crate::services::swarm_stacks::{PANEL_DB_SERVICE, PANEL_MIGRATE_SERVICE, PANEL_SERVICE};

const DUMP: &str = "database.sql";
const POSTGRES_USER: &str = "openoxide";

/// Where the panel's data lives, which decides how it is backed up.
pub enum SwarmDatabase {
    Sqlite(PathBuf),
    Postgres,
}

pub struct SwarmHost {
    pub docker: DockerCli,
    pub store: Store,
    pub run_dir: PathBuf,
    pub database: SwarmDatabase,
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

    async fn database_container(&self) -> Result<String, String> {
        let listed = self
            .docker
            .containers()
            .ps()
            .filter(ContainerFilter::label(
                "com.docker.swarm.service.name",
                PANEL_DB_SERVICE,
            ))
            .format("{{.Names}}")
            .run()
            .await
            .map_err(|e| format!("Could not look for the panel database: {e}"))?;
        listed
            .stdout
            .lines()
            .map(str::trim)
            .find(|name| !name.is_empty())
            .map(str::to_string)
            .ok_or_else(|| "The panel database is not running on this node.".to_string())
    }

    async fn write_private(&self, path: &std::path::Path, content: &str) -> Result<(), String> {
        let executor = CommandExecutor::Local(LocalExecutor::new());
        if let Some(parent) = path.parent() {
            OsCli::new(&executor)
                .dir(text(parent)?)
                .create()
                .run()
                .await
                .map_err(|e| e.to_string())?;
        }
        OsCli::new(&executor)
            .file(text(path)?)
            .write_stdin()
            .private()
            .execute(content)
            .await
            .map_err(|e| format!("Could not write {}: {e}", path.display()))
    }

    /// Runs the `panel-migrate` job once with the release's image, so migrations finish before any
    /// panel task of the new version starts.
    async fn run_migration(&self, image: &str) -> Result<(), String> {
        if self.docker.services().inspect(PANEL_MIGRATE_SERVICE).await.is_err() {
            // An older stack has no job; the panel migrates when it boots.
            return Ok(());
        }
        self.docker
            .services()
            .update(PANEL_MIGRATE_SERVICE)
            .image(image)
            .force()
            .run()
            .await
            .map_err(|e| format!("Could not start the migration job: {e}"))?;
        let deadline = tokio::time::Instant::now() + self.health_timeout;
        loop {
            let tasks = self
                .docker
                .services()
                .ps(PANEL_MIGRATE_SERVICE)
                .filter(TaskFilter::desired_state(TaskDesiredState::Running))
                .run_json()
                .await
                .map_err(|e| format!("Could not read the migration job: {e}"))?;
            if let Some(task) = tasks
                .iter()
                .find(|t| t.current_state.starts_with("Failed") || t.current_state.starts_with("Rejected"))
            {
                return Err(format!("Migration failed: {}", task.error));
            }
            if !tasks.is_empty() && tasks.iter().all(|t| t.current_state.starts_with("Complete")) {
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Err("The migration job did not finish in time.".to_string());
            }
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    }
}

pub struct SwarmHostSettings {
    pub docker: DockerCli,
    pub store: Store,
    pub run_dir: PathBuf,
    pub database: SwarmDatabase,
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
        match &self.database {
            SwarmDatabase::Sqlite(path) => database::backup(path, &self.backup_dir().join("database")).await,
            SwarmDatabase::Postgres => {
                let container = self.database_container().await?;
                let dump = self
                    .docker
                    .container(container)
                    .exec()
                    .run(["pg_dump", "-U", POSTGRES_USER, "--clean", "--if-exists", "openoxide"])
                    .await
                    .map_err(|e| format!("pg_dump failed: {e}"))?;
                if dump.stdout.trim().is_empty() {
                    return Err("pg_dump produced an empty backup.".into());
                }
                self.write_private(&self.backup_dir().join(DUMP), &dump.stdout).await
            }
        }
    }

    async fn activate(&self) -> Result<(), String> {
        *self.desired.lock().map_err(|e| e.to_string())? = self.image.clone();
        Ok(())
    }

    async fn migrate(&self) -> Result<(), String> {
        self.run_migration(&self.image).await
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
        match &self.database {
            SwarmDatabase::Sqlite(path) => {
                let backup = self.backup_dir();
                database::restore(path, &backup.join("database"), &backup.join("failed-database")).await
            }
            SwarmDatabase::Postgres => {
                let dump = tokio::fs::read(self.backup_dir().join(DUMP))
                    .await
                    .map_err(|e| format!("The database backup is missing: {e}"))?;
                let container = self.database_container().await?;
                self.docker
                    .container(container)
                    .exec()
                    .interactive()
                    .run_with_stdin(
                        ["psql", "-U", POSTGRES_USER, "-d", "openoxide", "-v", "ON_ERROR_STOP=1"],
                        dump,
                    )
                    .await
                    .map(drop)
                    .map_err(|e| format!("Restoring the database failed: {e}"))
            }
        }
    }
}
