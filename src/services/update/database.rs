//! Cold copies of the SQLite database, taken and restored only while the panel is stopped.

use std::path::{Path, PathBuf};

use os::OsCli;
use os::exec::{CommandExecutor, LocalExecutor};

use super::release::hex_sha256;

const SIDECARS: [&str; 3] = ["", "-wal", "-shm"];

/// The file behind a `sqlite:` URL; other databases cannot be rolled back and are refused.
pub fn sqlite_path(url: &str) -> Result<PathBuf, String> {
    let path = url
        .strip_prefix("sqlite://")
        .or_else(|| url.strip_prefix("sqlite:"))
        .map(|path| path.split('?').next().unwrap_or(path))
        .filter(|path| !path.is_empty() && *path != ":memory:")
        .ok_or("Dashboard updates back up SQLite only; back up and update this database manually.")?;
    std::path::absolute(path).map_err(|e| e.to_string())
}

pub async fn backup(database: &Path, into: &Path) -> Result<(), String> {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&executor);
    cli.dir(text(into)?).delete().run().await.map_err(|e| e.to_string())?;
    cli.dir(text(into)?).create().run().await.map_err(|e| e.to_string())?;

    if !database.is_file() {
        return Err(format!("The database {} does not exist.", database.display()));
    }
    for suffix in SIDECARS {
        let source = sidecar(database, suffix);
        if !source.is_file() {
            continue;
        }
        let copy = into.join(format!("database{suffix}"));
        copy_file(&cli, &source, &copy).await?;
        if digest(&source).await? != digest(&copy).await? {
            return Err("The database backup does not match the database.".into());
        }
    }
    Ok(())
}

/// Swaps the backup in. The database being replaced is moved to `keep`, never deleted.
pub async fn restore(database: &Path, from: &Path, keep: &Path) -> Result<(), String> {
    if !from.join("database").is_file() {
        return Err("The database backup is missing.".into());
    }
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&executor);
    cli.dir(text(keep)?).create().run().await.map_err(|e| e.to_string())?;
    // A repeated restore must not overwrite the first copy of the failed database with the backup.
    let preserved = keep.join("database").exists();

    for suffix in SIDECARS {
        let live = sidecar(database, suffix);
        if live.exists() {
            if preserved {
                cli.file(text(&live)?).delete().run().await.map_err(|e| e.to_string())?;
            } else {
                let kept = keep.join(format!("database{suffix}"));
                cli.file(text(&live)?)
                    .move_to(text(&kept)?)
                    .execute()
                    .await
                    .map_err(|e| e.to_string())?;
            }
        }
        let saved = from.join(format!("database{suffix}"));
        if saved.is_file() {
            copy_file(&cli, &saved, &live).await?;
        }
    }
    Ok(())
}

async fn copy_file(cli: &OsCli<'_>, source: &Path, target: &Path) -> Result<(), String> {
    cli.file(text(source)?)
        .copy(text(target)?)
        .force(false)
        .preserve(true)
        .execute()
        .await
        .map(drop)
        .map_err(|e| e.to_string())
}

async fn digest(path: &Path) -> Result<String, String> {
    let bytes = tokio::fs::read(path).await.map_err(|e| e.to_string())?;
    Ok(hex_sha256(&bytes))
}

fn sidecar(database: &Path, suffix: &str) -> PathBuf {
    let mut name = database.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

pub(super) fn text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not valid UTF-8", path.display()))
}
