//! Releases are announced by one Ed25519-signed manifest (a JWT), so a tampered download, mirror
//! or release asset is rejected before anything is installed.

use std::collections::BTreeMap;

use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation};
use laravel::http::client;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};

use super::journal::unix_now;
use crate::config::update::Update;

const CACHE_KEY: &str = "update:latest";
const BUNDLED_KEY: &str = include_str!("../../../deploy/release.pub");
const MAX_MANIFEST_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Artifact {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: String,
    pub channel: String,
    pub published_at: i64,
    #[serde(default)]
    pub notes: String,
    /// Oldest version whose database this release can migrate.
    #[serde(default)]
    pub min_version: Option<String>,
    /// Binary tarballs keyed by architecture.
    #[serde(default)]
    pub artifacts: BTreeMap<String, Artifact>,
    /// Content-addressed panel image (`repo@sha256:…`).
    #[serde(default)]
    pub image: Option<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Latest {
    /// The verified manifest and the signed token it came from.
    pub manifest: Option<Manifest>,
    pub token: Option<String>,
    pub checked_at: i64,
    pub error: Option<String>,
}

/// `(major, minor, patch)` of a stable `vX.Y.Z`; pre-releases are never offered.
pub fn parse_version(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let parsed = (
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    );
    parts.next().is_none().then_some(parsed)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!(
        (parse_version(candidate), parse_version(current)),
        (Some(candidate), Some(current)) if candidate > current
    )
}

/// Why `current` cannot move to this release, if it cannot.
pub fn incompatibility(manifest: &Manifest, current: &str) -> Option<String> {
    if !is_newer(&manifest.version, current) {
        return Some(format!("{} is not newer than {current}.", manifest.version));
    }
    let minimum = manifest.min_version.as_deref()?;
    let too_old = parse_version(current)
        .zip(parse_version(minimum))
        .is_none_or(|(a, b)| a < b);
    too_old.then(|| format!("{} can only upgrade from {minimum} or newer.", manifest.version))
}

pub fn public_key() -> Option<String> {
    laravel::config()
        .section::<Update>()
        .public_key
        .clone()
        .into_iter()
        .chain([BUNDLED_KEY.to_string()])
        .find_map(|key| pem(&key))
}

/// Accepts a PEM, a PEM with literal `\n` (as `.env` files hold it) or the bare base64 body.
fn pem(key: &str) -> Option<String> {
    let body: String = key
        .replace("\\n", "\n")
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#') && !line.starts_with("-----"))
        .collect();
    (!body.is_empty()).then(|| format!("-----BEGIN PUBLIC KEY-----\n{body}\n-----END PUBLIC KEY-----\n"))
}

pub fn verify(token: &str, public_key: &str) -> Result<Manifest, String> {
    let key = DecodingKey::from_ed_pem(public_key.as_bytes()).map_err(|e| format!("Invalid release key: {e}"))?;
    let mut validation = Validation::new(Algorithm::EdDSA);
    validation.required_spec_claims.clear();
    validation.validate_exp = false;
    let manifest = jsonwebtoken::decode::<Manifest>(token.trim(), &key, &validation)
        .map_err(|e| format!("The release signature could not be verified: {e}"))?
        .claims;
    if manifest.channel != "stable" || parse_version(&manifest.version).is_none() {
        return Err(format!("{} is not a stable release.", manifest.version));
    }
    Ok(manifest)
}

pub fn sign(manifest: &Manifest, private_key_pem: &[u8]) -> Result<String, String> {
    let key = EncodingKey::from_ed_pem(private_key_pem).map_err(|e| format!("Invalid signing key: {e}"))?;
    jsonwebtoken::encode(&Header::new(Algorithm::EdDSA), manifest, &key).map_err(|e| e.to_string())
}

pub async fn cached() -> Latest {
    laravel::cache::get(CACHE_KEY).await.ok().flatten().unwrap_or_default()
}

/// Fetches and verifies the feed. A failed check keeps the last verified release and says why.
pub async fn refresh() -> laravel::Result<Latest> {
    let mut latest = cached().await;
    latest.checked_at = unix_now();
    match fetch().await {
        Ok((manifest, token)) => {
            latest.manifest = Some(manifest);
            latest.token = Some(token);
            latest.error = None;
        }
        Err(error) => {
            tracing::debug!(%error, "Update check failed");
            latest.error = Some(error);
        }
    }
    laravel::cache::put(CACHE_KEY, latest.clone(), 30.days()).await?;
    Ok(latest)
}

async fn fetch() -> Result<(Manifest, String), String> {
    let key = public_key().ok_or("No release signing key is configured, so releases cannot be verified.")?;
    let feed = laravel::config().section::<Update>().feed.clone();
    let response = client::get(&feed)
        .await
        .map_err(|e| format!("Could not reach the release feed: {e}"))?;
    if !response.successful() {
        return Err(format!("The release feed answered {}.", response.status()));
    }
    if response.text().len() > MAX_MANIFEST_BYTES {
        return Err("The release manifest is implausibly large.".into());
    }
    let token = response.text().trim().to_string();
    Ok((verify(&token, &key)?, token))
}

pub fn hex_sha256(bytes: &[u8]) -> String {
    crate::services::agent::releases::hex_digest(bytes)
}
