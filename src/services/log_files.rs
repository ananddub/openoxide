use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use serde_json::Value;
use tokio::fs;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::config::logs::Logs;

/// Which table a log belongs to; each kind has its own directory under the log root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    Deployment,
    ServerSetup,
    AgentCommand,
    ScheduleRun,
    BackupRun,
}

impl LogKind {
    pub fn dir(self) -> &'static str {
        match self {
            Self::Deployment => "deployments",
            Self::ServerSetup => "server-setups",
            Self::AgentCommand => "agent-commands",
            Self::ScheduleRun => "schedule-runs",
            Self::BackupRun => "backup-runs",
        }
    }

    /// The value stored in `log_path`: relative to the log root, so moving the root breaks nothing.
    pub fn path(self, id: u64) -> String {
        format!("{}/{id}.log", self.dir())
    }
}

fn root() -> PathBuf {
    PathBuf::from(&laravel::config().section::<Logs>().dir)
}

/// The file a stored path points at, or `None` when it could escape the log root.
pub fn resolve(log_path: &str) -> Option<PathBuf> {
    let relative = Path::new(log_path);
    let safe = !log_path.is_empty()
        && relative
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    safe.then(|| root().join(relative))
}

fn unsafe_path(log_path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, format!("unsafe log path {log_path:?}"))
}

/// Replaces the file's contents, creating it (and its directory) when missing. The new text is
/// renamed into place, so a reader following the log never sees a half-written file.
pub async fn write(log_path: &str, text: &str) -> io::Result<()> {
    static WRITES: AtomicU64 = AtomicU64::new(0);

    let file = resolve(log_path).ok_or_else(|| unsafe_path(log_path))?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).await?;
    }
    let staging = file.with_extension(format!("tmp-{}", WRITES.fetch_add(1, Ordering::Relaxed)));
    fs::write(&staging, text).await?;
    let renamed = fs::rename(&staging, &file).await;
    if renamed.is_err() {
        let _ = fs::remove_file(&staging).await;
    }
    renamed
}

pub async fn append(log_path: &str, text: &str) -> io::Result<()> {
    let file = resolve(log_path).ok_or_else(|| unsafe_path(log_path))?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).await?;
    }
    let mut handle = fs::OpenOptions::new().create(true).append(true).open(file).await?;
    handle.write_all(text.as_bytes()).await
}

/// The whole log; empty when there is no path or the file is gone.
pub async fn read(log_path: Option<&str>) -> String {
    read_from(log_path, 0).await.0
}

/// The text past byte `from` (moved forward to a character boundary) and the file's total size.
pub async fn read_from(log_path: Option<&str>, from: usize) -> (String, usize) {
    let Some(file) = log_path.and_then(resolve) else {
        return (String::new(), 0);
    };
    let read = async {
        let mut handle = fs::File::open(file).await?;
        let size = handle.metadata().await?.len();
        let start = (from as u64).min(size);
        handle.seek(io::SeekFrom::Start(start)).await?;
        let mut bytes = Vec::new();
        handle.read_to_end(&mut bytes).await?;
        let skip = bytes
            .iter()
            .take_while(|byte| (**byte & 0b1100_0000) == 0b1000_0000)
            .count();
        let text = String::from_utf8_lossy(&bytes[skip..]).into_owned();
        Ok::<_, io::Error>((text, (start as usize) + bytes.len()))
    };
    read.await.unwrap_or_default()
}

/// At most the last `max_bytes` of the log, starting on a character boundary.
pub async fn tail(log_path: Option<&str>, max_bytes: u64) -> String {
    let Some(file) = log_path.and_then(resolve) else {
        return String::new();
    };
    let read = async {
        let mut handle = fs::File::open(file).await?;
        let size = handle.metadata().await?.len();
        let start = size.saturating_sub(max_bytes);
        handle.seek(io::SeekFrom::Start(start)).await?;
        let mut bytes = Vec::new();
        handle.read_to_end(&mut bytes).await?;
        let skip = if start > 0 {
            bytes
                .iter()
                .take_while(|byte| (**byte & 0b1100_0000) == 0b1000_0000)
                .count()
        } else {
            0
        };
        Ok::<_, io::Error>(String::from_utf8_lossy(&bytes[skip..]).into_owned())
    };
    read.await.unwrap_or_default()
}

/// Removes the file; a missing one is already what the caller wants.
pub async fn delete(log_path: Option<&str>) {
    let Some(file) = log_path.and_then(resolve) else {
        return;
    };
    if let Err(error) = fs::remove_file(&file).await
        && error.kind() != io::ErrorKind::NotFound
    {
        tracing::warn!(path = %file.display(), %error, "could not delete log file");
    }
}

pub async fn delete_all(paths: Vec<String>) {
    for path in &paths {
        delete(Some(path)).await;
    }
}

/// The record as JSON with its log file's text under `key`, which keeps the shape the pages
/// had when the text lived in the table.
pub async fn embed<T: Serialize>(record: &T, key: &str, log_path: Option<&str>) -> Value {
    let mut value = serde_json::to_value(record).unwrap_or_default();
    if let Value::Object(map) = &mut value {
        let text = read(log_path).await;
        map.insert(
            key.to_string(),
            if text.is_empty() {
                Value::Null
            } else {
                Value::String(text)
            },
        );
    }
    value
}

/// The ids that have a log file of this kind.
pub async fn list(kind: LogKind) -> Vec<u64> {
    let Some(dir) = resolve(kind.dir()) else {
        return Vec::new();
    };
    let Ok(mut entries) = fs::read_dir(dir).await else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name();
        if let Some(id) = name
            .to_str()
            .and_then(|name| name.strip_suffix(".log"))
            .and_then(|id| id.parse().ok())
        {
            ids.push(id);
        }
    }
    ids
}
