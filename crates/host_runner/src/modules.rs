//! Hot-swappable module store: `<dir>/<name>.wasm` active, `<name>.wasm.prev` rollback,
//! `.staging/` for verification before an atomic rename swap.

use crate::sandbox::{CompiledModule, Sandbox};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

pub const MAX_MODULE_BYTES: usize = 32 << 20;

#[derive(Debug)]
pub struct LoadedModule {
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub size: u64,
    pub module: CompiledModule,
}

#[derive(Debug)]
pub enum InstallError {
    BadName,
    TooLarge,
    ShaMismatch { expected: String, actual: String },
    Invalid(String),
    NoPrevious,
    Io(String),
}
impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadName => write!(f, "invalid module name"),
            Self::TooLarge => write!(f, "module exceeds {MAX_MODULE_BYTES} bytes"),
            Self::ShaMismatch { expected, actual } => write!(f, "sha256 mismatch: expected {expected}, got {actual}"),
            Self::Invalid(m) => write!(f, "invalid module: {m}"),
            Self::NoPrevious => write!(f, "no previous version to roll back to"),
            Self::Io(m) => write!(f, "io: {m}"),
        }
    }
}
impl From<std::io::Error> for InstallError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

#[derive(Default, Serialize, Deserialize)]
struct ManifestEntry {
    version: String,
    #[serde(default)]
    prev_version: String,
}

pub struct ModuleStore {
    dir: PathBuf,
    sandbox: Arc<Sandbox>,
    active: RwLock<HashMap<String, Arc<LoadedModule>>>,
    // Serialises swaps; readers only touch `active`.
    swap: std::sync::Mutex<()>,
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

impl ModuleStore {
    /// Opens the directory and loads every module; a corrupt active file falls back to `.prev`.
    pub fn open(dir: impl Into<PathBuf>, sandbox: Arc<Sandbox>) -> std::io::Result<Arc<Self>> {
        let dir = dir.into();
        fs::create_dir_all(dir.join(".staging"))?;
        purge_leftovers(&dir);
        let store = Arc::new(Self {
            dir,
            sandbox,
            active: RwLock::new(HashMap::new()),
            swap: Default::default(),
        });
        let manifest = store.read_manifest();
        for entry in fs::read_dir(&store.dir)? {
            let path = entry?.path();
            let Some(name) = path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(|n| n.strip_suffix(".wasm"))
            else {
                continue;
            };
            if !valid_name(name) {
                continue;
            }
            let version = manifest.get(name).map(|m| m.version.clone()).unwrap_or_default();
            if let Err(e) = store.load_file(name, &version, &path) {
                tracing::warn!("module {name} active file invalid ({e}); trying .prev");
                let prev = store.prev_path(name);
                if prev.exists() && fs::rename(&prev, &path).is_ok() {
                    let pv = manifest.get(name).map(|m| m.prev_version.clone()).unwrap_or_default();
                    let _ = store.load_file(name, &pv, &path);
                }
            }
        }
        Ok(store)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.wasm"))
    }
    fn prev_path(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.wasm.prev"))
    }
    fn read_manifest(&self) -> HashMap<String, ManifestEntry> {
        fs::read(self.dir.join("manifest.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    fn write_manifest(&self, m: &HashMap<String, ManifestEntry>) -> std::io::Result<()> {
        let tmp = self.dir.join(".manifest.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(m)?)?;
        fs::rename(tmp, self.dir.join("manifest.json"))?;
        sync_dir(&self.dir)
    }

    fn load_file(&self, name: &str, version: &str, path: &Path) -> Result<Arc<LoadedModule>, InstallError> {
        let bytes = fs::read(path)?;
        let loaded = self.build(name, version, &bytes)?;
        self.active
            .write()
            .expect("lock")
            .insert(name.to_string(), loaded.clone());
        Ok(loaded)
    }

    fn build(&self, name: &str, version: &str, bytes: &[u8]) -> Result<Arc<LoadedModule>, InstallError> {
        let module = self
            .sandbox
            .compile(bytes)
            .map_err(|e| InstallError::Invalid(format!("{e:#}")))?;
        self.sandbox
            .smoke_test(&module)
            .map_err(|e| InstallError::Invalid(format!("{e:#}")))?;
        Ok(Arc::new(LoadedModule {
            name: name.into(),
            version: version.into(),
            sha256: sha256_hex(bytes),
            size: bytes.len() as u64,
            module,
        }))
    }

    pub fn get(&self, name: &str) -> Option<Arc<LoadedModule>> {
        self.active.read().expect("lock").get(name).cloned()
    }

    pub fn list(&self) -> Vec<Arc<LoadedModule>> {
        let mut v: Vec<_> = self.active.read().expect("lock").values().cloned().collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// Stage -> verify sha -> compile + smoke test -> atomic swap. Nothing changes on failure.
    /// In-flight runs hold the old `Arc` and finish on the old code.
    pub fn install(
        &self,
        name: &str,
        version: &str,
        bytes: &[u8],
        expected_sha: &str,
    ) -> Result<Arc<LoadedModule>, InstallError> {
        if !valid_name(name) {
            return Err(InstallError::BadName);
        }
        if bytes.len() > MAX_MODULE_BYTES {
            return Err(InstallError::TooLarge);
        }
        let actual = sha256_hex(bytes);
        if !expected_sha.eq_ignore_ascii_case(&actual) {
            return Err(InstallError::ShaMismatch {
                expected: expected_sha.into(),
                actual,
            });
        }
        let loaded = self.build(name, version, bytes)?;

        let _guard = self.swap.lock().expect("lock");
        let staged = Staged(self.dir.join(".staging").join(format!("{name}.{actual}.wasm.tmp")));
        {
            let f = fs::File::create(&staged.0)?;
            std::io::Write::write_all(&mut &f, bytes)?;
            f.sync_all()?;
        }
        let active = self.path(name);
        let mut manifest = self.read_manifest();
        let entry = manifest.entry(name.to_string()).or_default();
        if active.exists() {
            fs::rename(&active, self.prev_path(name))?;
            entry.prev_version = std::mem::take(&mut entry.version);
        }
        fs::rename(&staged.0, &active)?;
        entry.version = version.to_string();
        sync_dir(&self.dir)?;
        self.write_manifest(&manifest)?;
        self.active
            .write()
            .expect("lock")
            .insert(name.to_string(), loaded.clone());
        Ok(loaded)
    }

    /// Swap `.prev` back in (and the current file becomes the new `.prev`).
    pub fn rollback(&self, name: &str) -> Result<Arc<LoadedModule>, InstallError> {
        if !valid_name(name) {
            return Err(InstallError::BadName);
        }
        let _guard = self.swap.lock().expect("lock");
        let prev = self.prev_path(name);
        if !prev.exists() {
            return Err(InstallError::NoPrevious);
        }
        let mut manifest = self.read_manifest();
        let entry = manifest.entry(name.to_string()).or_default();
        let version = entry.prev_version.clone();
        let loaded = self.build(name, &version, &fs::read(&prev)?)?;
        let active = self.path(name);
        let tmp = self.dir.join(format!(".{name}.swap"));
        if active.exists() {
            fs::rename(&active, &tmp)?;
        }
        fs::rename(&prev, &active)?;
        if tmp.exists() {
            fs::rename(&tmp, &prev)?;
        }
        std::mem::swap(&mut entry.version, &mut entry.prev_version);
        sync_dir(&self.dir)?;
        self.write_manifest(&manifest)?;
        self.active
            .write()
            .expect("lock")
            .insert(name.to_string(), loaded.clone());
        Ok(loaded)
    }
}

/// Removes the staged file unless it was renamed into place, whatever path leaves `install`.
struct Staged(PathBuf);
impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A crash mid-install can strand staging files, swap temps or a half-written manifest.
/// The active `.wasm` and `.wasm.prev` are never touched here.
fn purge_leftovers(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir.join(".staging")) {
        for e in entries.flatten() {
            let _ = fs::remove_file(e.path());
        }
    }
    let _ = fs::remove_file(dir.join(".manifest.tmp"));
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let name = e.file_name();
            let name = name.to_string_lossy();
            let Some(module) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".swap")) else {
                continue;
            };
            // Interrupted rollback: the swap file is the only copy of the displaced version.
            let prev = dir.join(format!("{module}.wasm.prev"));
            if prev.exists() || fs::rename(e.path(), &prev).is_err() {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    fs::File::open(dir)?.sync_all()
}
