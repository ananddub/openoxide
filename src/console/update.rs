use std::collections::BTreeMap;
use std::path::PathBuf;

use laravel::console::{Console, command};

use crate::actions::system_update;
use crate::services::update::journal::unix_now;
use crate::services::update::release::{self, Artifact, Manifest, hex_sha256};

/// The updater process the panel starts; it survives the panel's restart and resumes after its own.
#[command("update:run")]
pub async fn run(
    /// The update run recorded by the panel.
    run: String,
) -> laravel::Result<u8> {
    system_update::drive(&run).await?;
    Ok(0)
}

/// Sign the manifest a release publishes so panels can verify it.
#[command("release:manifest")]
pub async fn manifest(
    /// The release tag, e.g. v1.2.3.
    #[arg(long)]
    version: String,
    /// Ed25519 private key (PEM); keep it out of the repository.
    #[arg(long)]
    key: PathBuf,
    /// Binary tarballs as `arch=path`; may be repeated.
    #[arg(long)]
    artifact: Vec<String>,
    /// The pushed panel image as `repo@sha256:…`.
    #[arg(long)]
    image: Option<String>,
    /// Release notes shown in the dashboard.
    #[arg(long)]
    notes: Option<PathBuf>,
    /// Where the tarballs will be downloadable; defaults to the GitHub release.
    #[arg(long)]
    base_url: Option<String>,
    /// Oldest version that may upgrade straight to this one.
    #[arg(long)]
    min_version: Option<String>,
    #[arg(long, default_value = "dist/openoxide-release.jwt")] out: PathBuf,
    console: &mut Console,
) -> laravel::Result<u8> {
    if release::parse_version(&version).is_none() {
        console.error("Only stable vX.Y.Z releases are announced to panels.");
        return Ok(1);
    }
    let base = base_url.unwrap_or_else(|| format!("https://github.com/ananddub/openoxide/releases/download/{version}"));
    let mut artifacts = BTreeMap::new();
    for entry in artifact {
        let Some((arch, path)) = entry.split_once('=') else {
            console.error("Artifacts are given as arch=path.");
            return Ok(1);
        };
        let bytes = tokio::fs::read(path).await?;
        let name = std::path::Path::new(path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        artifacts.insert(
            arch.to_string(),
            Artifact {
                url: format!("{base}/{}", name.unwrap_or_default()),
                sha256: hex_sha256(&bytes),
                size: bytes.len() as u64,
            },
        );
    }
    if image.as_deref().is_some_and(|image| !image.contains("@sha256:")) {
        console.error("The image must be named by digest (repo@sha256:…).");
        return Ok(1);
    }
    let notes = match notes {
        Some(path) => tokio::fs::read_to_string(path).await?,
        None => String::new(),
    };

    let manifest = Manifest {
        version,
        channel: "stable".into(),
        published_at: unix_now(),
        notes,
        min_version,
        artifacts,
        image,
    };
    let token = match release::sign(&manifest, &tokio::fs::read(key).await?) {
        Ok(token) => token,
        Err(error) => {
            console.error(error);
            return Ok(1);
        }
    };
    if release::public_key().is_some_and(|key| release::verify(&token, &key).is_err()) {
        console.error("The signing key does not match the public key panels verify with.");
        return Ok(1);
    }
    if let Some(parent) = out.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&out, token).await?;
    console.success(format!("Signed {}.", out.display()));
    Ok(0)
}
