//! Published `openoxide-host` builds and `.wasm` modules, plus the auto-publish check that lets
//! server setup use a staged build (`scripts/build-host.sh`) without a manual publish step.

use std::path::{Path, PathBuf};

use laravel::model::create;
use laravel::storage;
use sha2::{Digest, Sha256};

use crate::config::agent::Agent;
use crate::models::{AgentModule, AgentRelease, Server};

/// Directory `scripts/build-host.sh` stages builds in.
const STAGING_DIR: &str = "storage/app/agent";
const DEFAULT_VERSION: &str = "0.1.0";
/// Length of the content hash in a version label; `openoxide-host` reports the same.
const BUILD_HASH_LEN: usize = 12;
/// Modules published together with every staged host build.
const STAGED_MODULES: [(&str, &str); 1] = [("monitor", "wasm_monitor")];

pub const HOST_BINARY: &str = "openoxide-host";

pub fn is_known_arch(arch: &str) -> bool {
    matches!(arch, "x86_64" | "aarch64")
}

pub async fn latest_for(arch: &str) -> laravel::Result<Option<AgentRelease>> {
    let channel = laravel::config().section::<Agent>().channel.clone();

    AgentRelease::query()
        .filter(AgentRelease::arch.eq(arch))
        .filter(AgentRelease::channel.eq(channel))
        .filter(AgentRelease::storage_path.ends_with(format!("/{HOST_BINARY}")))
        .order_by(AgentRelease::id.desc())
        .first()
        .await
}

pub fn public_url() -> String {
    let config = laravel::config();
    let url = config
        .section::<Agent>()
        .public_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or_else(|| config.app.url.trim());

    url.trim_end_matches('/').to_string()
}

pub fn is_loopback_url(url: &str) -> bool {
    host_of(url).is_some_and(|host| host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1" || host == "::1")
}

pub fn host_of(url: &str) -> Option<&str> {
    let without_scheme = url.trim().split_once("://").map_or(url.trim(), |(_, rest)| rest);
    let authority = without_scheme.split('/').next().unwrap_or("");
    let host = if let Some(rest) = authority.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    (!host.is_empty()).then_some(host)
}

/// `host:port` a dial-out `openoxide-host` connects to: the panel's public host plus the tunnel port,
/// unless `OPENOXIDE_TUNNEL_PUBLIC` names it explicitly.
pub fn tunnel_address() -> Option<String> {
    let section = laravel::config().section::<Agent>().clone();
    if let Some(explicit) = explicit_tunnel(&section) {
        return Some(explicit);
    }
    let port = published_tunnel_port(&section)?;
    Some(format!("{}:{port}", host_of(&public_url())?))
}

/// Like [`tunnel_address`], but the panel's own machine dials loopback: its public address often
/// does not route back to itself (cloud NAT, home routers, firewalls).
pub fn tunnel_address_for(server: &Server) -> Option<String> {
    let section = laravel::config().section::<Agent>().clone();
    let listens_on_loopback = section.tunnel_listen.as_deref().is_some_and(|listen| {
        let host = listen.trim().rsplit_once(':').map_or("", |(host, _)| host);
        matches!(host, "0.0.0.0" | "[::]" | "127.0.0.1" | "localhost")
    });
    let same_machine = ["host.docker.internal", "localhost", "127.0.0.1", "::1"]
        .iter()
        .any(|host| server.host.trim().eq_ignore_ascii_case(host));
    if explicit_tunnel(&section).is_none() && same_machine && listens_on_loopback {
        return published_tunnel_port(&section).map(|port| format!("127.0.0.1:{port}"));
    }
    tunnel_address()
}

fn explicit_tunnel(section: &Agent) -> Option<String> {
    let explicit = section.tunnel_public.as_deref()?.trim();
    (!explicit.is_empty()).then(|| explicit.to_string())
}

fn published_tunnel_port(section: &Agent) -> Option<String> {
    let (_, listen) = section.tunnel_listen.as_deref()?.trim().rsplit_once(':')?;
    Some(
        section
            .tunnel_port
            .map_or_else(|| listen.to_string(), |port| port.to_string()),
    )
}

pub fn hex_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `<base>+<content hash>`, so every distinct build has its own version.
pub fn version_label(version: &str, sha256: &str) -> String {
    let base = version.split_once('+').map_or(version, |(base, _)| base);
    format!("{base}+{}", &sha256[..BUILD_HASH_LEN])
}

/// Whether a host reporting `reported` runs `release`. The content hash decides when the host sends
/// one; hosts built before that report a bare version.
pub fn runs_release(reported: Option<&str>, release: &AgentRelease) -> bool {
    reported.is_some_and(|reported| match reported.split_once('+') {
        Some((_, hash)) if hash.len() == BUILD_HASH_LEN => release.sha256.starts_with(hash),
        _ => reported == release.version,
    })
}

/// Drops releases of the retired WebSocket `openoxide-agent`, which hosts cannot run; `latest_for`
/// already ignores them, but they would collide with a host published under the same version.
async fn retire_legacy_agents(arch: &str) -> laravel::Result<()> {
    AgentRelease::query()
        .filter(AgentRelease::arch.eq(arch))
        .filter(AgentRelease::storage_path.ends_with("/openoxide-agent"))
        .delete()
        .await?;
    Ok(())
}

/// Makes `bytes` the latest release for `arch`; a no-op when they already are.
pub async fn publish_release(version: &str, arch: &str, bytes: Vec<u8>) -> laravel::Result<AgentRelease> {
    retire_legacy_agents(arch).await?;
    let sha256 = hex_digest(&bytes);
    if let Some(latest) = latest_for(arch).await?
        && latest.sha256 == sha256
    {
        return Ok(latest);
    }

    let section = laravel::config().section::<Agent>().clone();
    let version = version_label(version, &sha256);
    let storage_path = format!("agent/{arch}/{version}/{HOST_BINARY}");
    let size = i64::try_from(bytes.len()).unwrap_or(i64::MAX);

    storage::disk(&section.disk)?.put(&storage_path, bytes).await?;
    // Re-publishing an older build moves it back to the front.
    AgentRelease::query()
        .filter(AgentRelease::arch.eq(arch))
        .filter(AgentRelease::version.eq(version.as_str()))
        .delete()
        .await?;

    create!(AgentRelease {
        version: version.as_str(),
        arch: arch,
        sha256: sha256.as_str(),
        size: size,
        storage_path: storage_path.as_str(),
        disk: section.disk.as_str(),
        channel: section.channel.as_str(),
    })
    .await
}

pub async fn latest_module(name: &str) -> laravel::Result<Option<AgentModule>> {
    AgentModule::query()
        .filter(AgentModule::name.eq(name))
        .order_by(AgentModule::id.desc())
        .first()
        .await
}

/// Makes `bytes` the latest version of module `name`; a no-op when they already are.
pub async fn publish_module(name: &str, version: &str, bytes: Vec<u8>) -> laravel::Result<AgentModule> {
    let sha256 = hex_digest(&bytes);
    if let Some(latest) = latest_module(name).await?
        && latest.sha256 == sha256
    {
        return Ok(latest);
    }

    let disk = laravel::config().section::<Agent>().disk.clone();
    let version = version_label(version, &sha256);
    let storage_path = format!("agent/modules/{name}/{version}.wasm");
    let size = i64::try_from(bytes.len()).unwrap_or(i64::MAX);

    storage::disk(&disk)?.put(&storage_path, bytes).await?;
    AgentModule::query()
        .filter(AgentModule::name.eq(name))
        .filter(AgentModule::version.eq(version.as_str()))
        .delete()
        .await?;

    create!(AgentModule {
        name: name,
        version: version.as_str(),
        sha256: sha256.as_str(),
        size: size,
        storage_path: storage_path.as_str(),
        disk: disk.as_str(),
    })
    .await
}

/// A host build found on disk, ready to publish.
pub struct StagedHost {
    pub binary: PathBuf,
    pub version: String,
}

/// Looks in `<root>/<arch>/` (written by `scripts/build-host.sh`), then in the cargo target dir.
pub fn find_staged_host(root: &Path, arch: &str) -> Option<StagedHost> {
    let staged = root.join(STAGING_DIR).join(arch);
    let built = root
        .join("target")
        .join(format!("{arch}-unknown-linux-musl"))
        .join("agent")
        .join(HOST_BINARY);

    let binary = [staged.join(HOST_BINARY), built]
        .into_iter()
        .find(|path| path.is_file())?;
    let version = std::fs::read_to_string(staged.join("VERSION"))
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_VERSION.to_string());

    Some(StagedHost { binary, version })
}

fn find_staged_module(root: &Path, file: &str, built: &str) -> Option<PathBuf> {
    [
        root.join(STAGING_DIR).join("modules").join(format!("{file}.wasm")),
        root.join("target/wasm32-unknown-unknown/wasm")
            .join(format!("{built}.wasm")),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

/// The auto-publish check run before every install: publishes a staged build never published before.
/// A build that was published once is left alone, so a stale staging directory cannot downgrade hosts.
pub async fn publish_staged(root: &Path, arch: &str) -> laravel::Result<Option<AgentRelease>> {
    let Some(staged) = find_staged_host(root, arch) else {
        return Ok(None);
    };
    let bytes = tokio::fs::read(&staged.binary).await?;
    let known = AgentRelease::query()
        .filter(AgentRelease::arch.eq(arch))
        .filter(AgentRelease::sha256.eq(hex_digest(&bytes)))
        .first()
        .await?
        .is_some();
    let release = if known {
        None
    } else {
        let release = publish_release(&staged.version, arch, bytes).await?;
        tracing::info!(version = %release.version, arch, "Published the staged openoxide-host build");
        Some(release)
    };

    publish_staged_modules(root, &staged.version, false).await?;
    Ok(release)
}

/// Publishes staged `.wasm` modules whose content changed. `promote` also brings back a build that was
/// published earlier, which only an explicit publish may do.
pub async fn publish_staged_modules(root: &Path, version: &str, promote: bool) -> laravel::Result<Vec<AgentModule>> {
    let mut published = Vec::new();
    for (name, built) in STAGED_MODULES {
        let Some(path) = find_staged_module(root, name, built) else {
            continue;
        };
        let bytes = tokio::fs::read(path).await?;
        if !bytes.starts_with(b"\0asm") {
            continue;
        }
        let sha256 = hex_digest(&bytes);
        let is_latest = latest_module(name).await?.is_some_and(|module| module.sha256 == sha256);
        let known = AgentModule::query()
            .filter(AgentModule::name.eq(name))
            .filter(AgentModule::sha256.eq(sha256.as_str()))
            .first()
            .await?
            .is_some();
        if is_latest || (known && !promote) {
            continue;
        }
        published.push(publish_module(name, version, bytes).await?);
    }
    Ok(published)
}

#[cfg(test)]
#[path = "releases_test.rs"]
mod tests;
