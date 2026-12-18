//! Packs the panel's database and storage directory into one archive.

use std::path::{Path, PathBuf};

use os::OsCli;
use os::exec::{CommandExecutor, LocalExecutor};

/// Left out of the archive: logs, and what a reinstall or update brings back.
const SKIPPED: [&str; 5] = [
    "./logs",
    "./app/logs",
    "./app/updates",
    "./app/agent",
    "./app/panel-backups",
];
/// The key the Docker entrypoint keeps on the storage volume.
const APP_KEY_FILE: &str = "./app-key";

pub struct Source {
    pub storage: PathBuf,
    pub database: PathBuf,
    /// Written into the archive as `app.key` when set.
    pub app_key: Option<String>,
}

/// Copies the database and its write-ahead log into `work`. The caller holds the database's write lock,
/// so the two files cannot change in between.
pub async fn snapshot(database: &Path, work: &Path) -> Result<(), String> {
    if !database.is_file() {
        return Err(format!("The database {} does not exist.", database.display()));
    }
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&executor);
    let into = work.join("database");
    cli.dir(text(&into)?)
        .create()
        .with_parents()
        .run()
        .await
        .map_err(|e| e.to_string())?;
    for suffix in ["", "-wal"] {
        let mut source = database.as_os_str().to_owned();
        source.push(suffix);
        let source = PathBuf::from(source);
        if !source.is_file() {
            continue;
        }
        cli.file(text(&source)?)
            .copy(text(&into.join(format!("database.sqlite{suffix}")))?)
            .execute()
            .await
            .map_err(|e| format!("Could not copy the database: {e}"))?;
    }
    Ok(())
}

/// Writes `panel.tar.gz` in `work` from the snapshot there and the storage directory. The live database
/// files are left out in favour of the snapshot.
pub async fn archive(source: &Source, work: &Path) -> Result<PathBuf, String> {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let archive = work.join("panel.tar.gz");
    let mut tar = OsCli::new(&executor)
        .archive(text(&archive)?)
        .tar()
        .create()
        .exclude(APP_KEY_FILE);
    for skipped in SKIPPED {
        tar = tar.exclude(skipped);
    }
    if let Ok(inside) = source.database.strip_prefix(&source.storage) {
        for suffix in ["", "-wal", "-shm", "-journal"] {
            tar = tar.exclude(format!("./{}{suffix}", text(inside)?));
        }
    }
    tar = tar
        .entry_from(text(&source.storage)?, ".")
        .entry_from(text(work)?, "database");
    if let Some(key) = &source.app_key {
        let key_file = work.join("app.key");
        write_private(&key_file, key).await?;
        tar = tar.entry_from(text(work)?, "app.key");
    }
    let output = tar
        .run()
        .await
        .map_err(|e| format!("Could not archive the panel: {e}"))?;
    if !output.success() {
        return Err(format!("Could not archive the panel: {}", output.stderr));
    }
    Ok(archive)
}

async fn write_private(path: &Path, contents: &str) -> Result<(), String> {
    use tokio::io::AsyncWriteExt;

    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .await
        .map_err(|e| e.to_string())?;
    file.write_all(contents.as_bytes()).await.map_err(|e| e.to_string())?;
    file.flush().await.map_err(|e| e.to_string())
}

fn text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not valid UTF-8", path.display()))
}
