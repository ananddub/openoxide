//! Scoped filesystem capability: read, atomic write and list beneath `Policy::fs_roots`.
//! Paths must be absolute without `..`, and symlinks may not lead outside a root.

use super::exec::Policy;
use serde::Deserialize;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_READ_BYTES: u64 = 1 << 20;
pub const MAX_WRITE_BYTES: usize = 4 << 20;
const MAX_LIST_ENTRIES: usize = 4096;

#[derive(Deserialize)]
pub struct PathRequest {
    pub path: String,
}

#[derive(Deserialize)]
pub struct WriteRequest {
    pub path: String,
    pub content: String,
    #[serde(default)]
    pub mode: Option<u32>,
}

fn clean_absolute(path: &str) -> Result<PathBuf, String> {
    let p = Path::new(path);
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) || path.contains('\0') {
        return Err(format!("path `{path}` must be absolute and free of `..`"));
    }
    Ok(p.to_path_buf())
}

fn canonical_roots(policy: &Policy) -> Vec<PathBuf> {
    policy.fs_roots.iter().filter_map(|r| r.canonicalize().ok()).collect()
}

fn within(roots: &[PathBuf], p: &Path) -> bool {
    roots.iter().any(|r| p.starts_with(r))
}

/// Resolves an existing path, following symlinks, and proves it is still inside a root.
fn resolve_existing(policy: &Policy, path: &str) -> Result<PathBuf, String> {
    let p = clean_absolute(path)?;
    let real = p.canonicalize().map_err(|e| format!("{path}: {e}"))?;
    within(&canonical_roots(policy), &real)
        .then_some(real)
        .ok_or_else(|| format!("path `{path}` is outside the allowed roots"))
}

pub fn read(policy: &Policy, req: &PathRequest) -> Result<Vec<u8>, String> {
    let real = resolve_existing(policy, &req.path)?;
    let meta = std::fs::metadata(&real).map_err(|e| e.to_string())?;
    if !meta.is_file() {
        return Err(format!("`{}` is not a regular file", req.path));
    }
    if meta.len() > MAX_READ_BYTES {
        return Err(format!("`{}` exceeds {MAX_READ_BYTES} bytes", req.path));
    }
    std::fs::read(real).map_err(|e| e.to_string())
}

/// JSON array of `{name, kind, size}`, sorted by name.
pub fn list(policy: &Policy, req: &PathRequest) -> Result<Vec<u8>, String> {
    let real = resolve_existing(policy, &req.path)?;
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(real)
        .map_err(|e| e.to_string())?
        .take(MAX_LIST_ENTRIES)
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let meta = entry.metadata().map_err(|e| e.to_string())?;
        let kind = match entry.file_type().map_err(|e| e.to_string())? {
            t if t.is_symlink() => "symlink",
            t if t.is_dir() => "dir",
            t if t.is_file() => "file",
            _ => "other",
        };
        entries.push(serde_json::json!({
            "name": entry.file_name().to_string_lossy(),
            "kind": kind,
            "size": meta.len(),
        }));
    }
    entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    serde_json::to_vec(&entries).map_err(|e| e.to_string())
}

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Writes beside the target and renames over it, so readers see the old or the new file, never a mix.
/// The temp file is removed on every failure path.
pub fn atomic_write(policy: &Policy, req: &WriteRequest) -> Result<usize, String> {
    if req.content.len() > MAX_WRITE_BYTES {
        return Err(format!("content exceeds {MAX_WRITE_BYTES} bytes"));
    }
    let target = clean_absolute(&req.path)?;
    let name = target
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("path has no file name")?
        .to_string();
    let parent = target.parent().ok_or("path has no parent")?;
    let real_parent = parent
        .canonicalize()
        .map_err(|e| format!("{}: {e}", parent.display()))?;
    if !within(&canonical_roots(policy), &real_parent) {
        return Err(format!("path `{}` is outside the allowed roots", req.path));
    }
    let dest = real_parent.join(&name);
    if std::fs::symlink_metadata(&dest).is_ok_and(|m| !m.is_file()) {
        return Err(format!("`{}` exists and is not a regular file", req.path));
    }
    let tmp = real_parent.join(format!(
        ".{name}.{}-{}.tmp",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(req.content.as_bytes())?;
        if let Some(mode) = req.mode {
            use std::os::unix::fs::PermissionsExt;
            f.set_permissions(std::fs::Permissions::from_mode(mode & 0o777))?;
        }
        f.sync_all()?;
        std::fs::rename(&tmp, &dest)?;
        std::fs::File::open(&real_parent)?.sync_all()
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.to_string());
    }
    Ok(req.content.len())
}

#[cfg(test)]
#[path = "fs_test.rs"]
mod tests;
