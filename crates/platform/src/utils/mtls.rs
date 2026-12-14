//! mTLS material for panel↔agent gRPC: one CA signs an agent server cert and
//! a panel client cert. The agent trusts the CA to verify the panel's client
//! cert (`client_ca_root`); the panel trusts the same CA to verify the agent's
//! server cert and presents its client cert during the handshake.

use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair,
    KeyUsagePurpose, SanType, date_time_ymd,
};

pub struct Pem {
    pub cert: String,
    pub key: String,
}

pub struct MtlsBundle {
    /// CA certificate PEM — trusted by both sides.
    pub ca_cert: String,
    /// Agent gRPC server identity (SANs cover its reachable names).
    pub agent_server: Pem,
    /// Panel gRPC client identity.
    pub panel_client: Pem,
}

/// The CA outlives every leaf it signs; leaves are reissued on each install anyway.
const CA_YEARS: i32 = 20;
const LEAF_YEARS: i32 = 10;

fn current_year() -> i32 {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    1970 + (secs / 31_556_952) as i32
}

/// Starts a year back so a VM with a skewed clock never sees a "not yet valid" certificate, and ends
/// years out so expiry never silently drops a link.
fn set_validity(params: &mut CertificateParams, years: i32) {
    let year = current_year();
    params.not_before = date_time_ymd(year - 1, 1, 1);
    params.not_after = date_time_ymd(year + years, 12, 31);
}

fn distinguished(cn: &str) -> DistinguishedName {
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, cn);
    dn.push(DnType::OrganizationName, "OpenOxide");
    dn
}

/// A freshly generated CA: its cert + private key in PEM. Persist both so the
/// same CA can sign future leaf certs.
pub struct CaMaterial {
    pub cert_pem: String,
    pub key_pem: String,
}

/// Builds a standalone CA (cert + key). Store both; the key must never leave
/// the panel.
pub fn generate_ca() -> Result<CaMaterial, String> {
    let mut ca_params = CertificateParams::new(Vec::new()).map_err(|e| format!("ca params: {e}"))?;
    ca_params.distinguished_name = distinguished("OpenOxide mTLS CA");
    set_validity(&mut ca_params, CA_YEARS);
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let ca_key = KeyPair::generate().map_err(|e| format!("ca key: {e}"))?;
    let ca = ca_params.self_signed(&ca_key).map_err(|e| format!("ca sign: {e}"))?;
    Ok(CaMaterial {
        cert_pem: ca.pem(),
        key_pem: ca_key.serialize_pem(),
    })
}

/// Reloads a persisted CA and signs a fresh agent-server + panel-client set.
/// `agent_sans` are the names/IPs the panel uses to reach the agent.
pub fn sign_leaves(ca_cert_pem: &str, ca_key_pem: &str, agent_sans: &[String]) -> Result<MtlsBundle, String> {
    let ca_key = KeyPair::from_pem(ca_key_pem).map_err(|e| format!("load ca key: {e}"))?;
    let ca_params = CertificateParams::from_ca_cert_pem(ca_cert_pem).map_err(|e| format!("load ca cert: {e}"))?;
    let ca = ca_params.self_signed(&ca_key).map_err(|e| format!("rebuild ca: {e}"))?;

    let mut server_params = CertificateParams::new(Vec::new()).map_err(|e| format!("server params: {e}"))?;
    server_params.distinguished_name = distinguished("openoxide-agent");
    server_params.subject_alt_names = san_list(agent_sans);
    server_params.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::KeyEncipherment];
    server_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let server_key = KeyPair::generate().map_err(|e| format!("server key: {e}"))?;
    let server_cert = server_params
        .signed_by(&server_key, &ca, &ca_key)
        .map_err(|e| format!("server sign: {e}"))?;

    let mut client_params = CertificateParams::new(Vec::new()).map_err(|e| format!("client params: {e}"))?;
    client_params.distinguished_name = distinguished("openoxide-panel");
    client_params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    client_params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ClientAuth];
    let client_key = KeyPair::generate().map_err(|e| format!("client key: {e}"))?;
    let client_cert = client_params
        .signed_by(&client_key, &ca, &ca_key)
        .map_err(|e| format!("client sign: {e}"))?;

    Ok(MtlsBundle {
        ca_cert: ca_cert_pem.to_string(),
        agent_server: Pem {
            cert: format!("{}{}", server_cert.pem(), ca_cert_pem),
            key: server_key.serialize_pem(),
        },
        panel_client: Pem {
            cert: format!("{}{}", client_cert.pem(), ca_cert_pem),
            key: client_key.serialize_pem(),
        },
    })
}

/// Builds a fresh CA + leaf set in one shot (CA not retained). Prefer
/// `generate_ca` + `sign_leaves` when the CA is persisted.
pub fn generate(agent_sans: &[String]) -> Result<MtlsBundle, String> {
    let ca = generate_ca()?;
    sign_leaves(&ca.cert_pem, &ca.key_pem, agent_sans)
}

/// A complete per-server identity set. Every field is unique to one server so a
/// leak is contained to that server. PEM strings.
#[derive(Clone)]
pub struct ServerMtls {
    pub ca_cert: String,
    pub ca_key: String,
    pub panel_cert: String,
    pub panel_key: String,
    pub agent_cert: String,
    pub agent_key: String,
}

/// Generates a brand-new per-server set: its own CA, plus panel-client and
/// agent-server identities signed by that CA. Called once per server.
pub fn generate_server_mtls(agent_sans: &[String]) -> Result<ServerMtls, String> {
    let ca = generate_ca()?;
    let bundle = sign_leaves(&ca.cert_pem, &ca.key_pem, agent_sans)?;
    Ok(ServerMtls {
        ca_cert: ca.cert_pem,
        ca_key: ca.key_pem,
        panel_cert: bundle.panel_client.cert,
        panel_key: bundle.panel_client.key,
        agent_cert: bundle.agent_server.cert,
        agent_key: bundle.agent_server.key,
    })
}

/// The DNS name a server's agent certificate carries. The panel matches it against the server a
/// tunnel token authenticates, so a certificate stolen from one server cannot speak for another.
pub fn agent_identity(server_id: i64) -> String {
    format!("openoxide-agent-{server_id}")
}

fn rebuild_ca(ca_cert_pem: &str, ca_key_pem: &str) -> Result<(rcgen::Certificate, KeyPair), String> {
    let ca_key = KeyPair::from_pem(ca_key_pem).map_err(|e| format!("load ca key: {e}"))?;
    let ca_params = CertificateParams::from_ca_cert_pem(ca_cert_pem).map_err(|e| format!("load ca cert: {e}"))?;
    let ca = ca_params.self_signed(&ca_key).map_err(|e| format!("rebuild ca: {e}"))?;
    Ok((ca, ca_key))
}

/// A leaf usable as both TLS server and TLS client: the agent serves direct gRPC with it and presents
/// it when dialing the panel's tunnel; the panel does the same in the other direction.
fn sign_dual_leaf(ca_cert_pem: &str, ca_key_pem: &str, cn: &str, sans: &[String]) -> Result<Pem, String> {
    let (ca, ca_key) = rebuild_ca(ca_cert_pem, ca_key_pem)?;
    let mut params = CertificateParams::new(Vec::new()).map_err(|e| format!("leaf params: {e}"))?;
    params.distinguished_name = distinguished(cn);
    set_validity(&mut params, LEAF_YEARS);
    let mut unique: Vec<String> = Vec::new();
    for san in sans {
        if !unique.iter().any(|seen| seen == san) {
            unique.push(san.clone());
        }
    }
    params.subject_alt_names = san_list(&unique);
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature, KeyUsagePurpose::KeyEncipherment];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth, ExtendedKeyUsagePurpose::ClientAuth];
    let key = KeyPair::generate().map_err(|e| format!("leaf key: {e}"))?;
    let cert = params
        .signed_by(&key, &ca, &ca_key)
        .map_err(|e| format!("leaf sign: {e}"))?;
    Ok(Pem {
        cert: format!("{}{}", cert.pem(), ca_cert_pem),
        key: key.serialize_pem(),
    })
}

/// Per-server agent certificate: SANs are [`agent_identity`] plus the names the panel reaches the agent by.
pub fn sign_agent_leaf(
    ca_cert_pem: &str,
    ca_key_pem: &str,
    server_id: i64,
    reach_sans: &[String],
) -> Result<Pem, String> {
    // `openoxide-host`, localhost and loopback keep verification working for local and tunnelled dials.
    let mut sans: Vec<String> = [
        agent_identity(server_id).as_str(),
        "openoxide-host",
        "localhost",
        "127.0.0.1",
    ]
    .map(String::from)
    .into();
    sans.extend_from_slice(reach_sans);
    sign_dual_leaf(ca_cert_pem, ca_key_pem, &agent_identity(server_id), &sans)
}

/// The panel's own certificate: serves the tunnel listener and is the client cert for direct dials.
pub fn sign_panel_identity(ca_cert_pem: &str, ca_key_pem: &str, sans: &[String]) -> Result<Pem, String> {
    let mut all: Vec<String> = ["openoxide-panel", "localhost", "127.0.0.1"].map(String::from).into();
    all.extend_from_slice(sans);
    sign_dual_leaf(ca_cert_pem, ca_key_pem, "openoxide-panel", &all)
}

/// The panel-level root CA plus the panel's identity, persisted under one directory (`ca.crt`,
/// `ca.key`, `panel.crt`, `panel.key`, all 0600). One CA signs every server's leaf, which is what lets
/// a single tunnel listener verify any agent before it has said which server it is.
pub struct PanelPki {
    pub ca_cert: String,
    pub ca_key: String,
    pub panel: Pem,
}

impl PanelPki {
    /// Loads the CA from `dir`, creating it on first use. `panel_sans` are the names agents use to
    /// reach the panel; the panel certificate is reissued (same CA) when they change.
    pub fn load_or_create(dir: &std::path::Path, panel_sans: &[String]) -> Result<Self, String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let (ca_cert, ca_key) = Self::load_or_create_ca(dir)?;

        let mut wanted = panel_sans.to_vec();
        wanted.sort();
        wanted.dedup();
        let wanted = wanted.join("\n");
        let (crt, key, sans) = (dir.join("panel.crt"), dir.join("panel.key"), dir.join("panel.sans"));
        let current = std::fs::read_to_string(&sans).ok();
        if let (Ok(cert), Ok(key_pem), Some(have)) =
            (std::fs::read_to_string(&crt), std::fs::read_to_string(&key), current)
            && have == wanted
            && cert.ends_with(&ca_cert)
        {
            return Ok(Self {
                ca_cert,
                ca_key,
                panel: Pem { cert, key: key_pem },
            });
        }
        let panel = sign_panel_identity(&ca_cert, &ca_key, panel_sans)?;
        // `panel.sans` goes first and comes back last: without it the pair is reissued, so a crash
        // in between never leaves a certificate in use beside another one's key.
        if let Err(error) = std::fs::remove_file(&sans)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(format!("remove {}: {error}", sans.display()));
        }
        write_secret(&crt, &panel.cert)?;
        write_secret(&key, &panel.key)?;
        write_secret(&sans, &wanted)?;
        Ok(Self { ca_cert, ca_key, panel })
    }

    /// Two processes (web + queue worker) may race on first use: files are published with a hard link
    /// so exactly one CA wins and the loser reads the winner's.
    fn load_or_create_ca(dir: &std::path::Path) -> Result<(String, String), String> {
        let (crt, key) = (dir.join("ca.crt"), dir.join("ca.key"));
        let read = || Some((std::fs::read_to_string(&crt).ok()?, std::fs::read_to_string(&key).ok()?));
        if let Some(found) = read() {
            return Ok(found);
        }
        let ca = generate_ca()?;
        let pid = std::process::id();
        let (tmp_crt, tmp_key) = (
            dir.join(format!("ca.crt.{pid}.tmp")),
            dir.join(format!("ca.key.{pid}.tmp")),
        );
        write_secret(&tmp_crt, &ca.cert_pem)?;
        write_secret(&tmp_key, &ca.key_pem)?;
        // Cert first, key last: a reader needs both, so it never sees a half-published CA as complete.
        let published = std::fs::hard_link(&tmp_crt, &crt).is_ok() && std::fs::hard_link(&tmp_key, &key).is_ok();
        let _ = std::fs::remove_file(&tmp_crt);
        let _ = std::fs::remove_file(&tmp_key);
        if published {
            return Ok((ca.cert_pem, ca.key_pem));
        }
        for _ in 0..50 {
            if let Some(found) = read() {
                return Ok(found);
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        Err(format!("could not load or create the CA in {}", dir.display()))
    }
}

fn san_list(sans: &[String]) -> Vec<SanType> {
    let mut out = Vec::new();
    for value in sans {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match value.parse::<std::net::IpAddr>() {
            Ok(ip) => out.push(SanType::IpAddress(ip)),
            Err(_) => {
                if let Ok(dns) = value.to_owned().try_into() {
                    out.push(SanType::DnsName(dns));
                }
            }
        }
    }
    if out.is_empty()
        && let Ok(dns) = "openoxide-agent".to_owned().try_into()
    {
        out.push(SanType::DnsName(dns));
    }
    out
}

/// Writes an owner-only sibling and renames it over `path`, so readers never see a partial file.
fn write_secret(path: &std::path::Path, contents: &str) -> Result<(), String> {
    use std::io::Write;
    static SEQUENCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    let sequence = SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut staged = path.as_os_str().to_owned();
    staged.push(format!(".{}.{sequence}.new", std::process::id()));
    let staged = std::path::PathBuf::from(staged);

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // A crashed process with the same id (containers reuse them) may have left one behind.
    let _ = std::fs::remove_file(&staged);
    let written = options
        .open(&staged)
        .and_then(|mut file| {
            file.write_all(contents.as_bytes())?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&staged, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    written.map_err(|e| format!("write {}: {e}", path.display()))
}

/// Persistence for the per-server sets, implemented by the application.
pub trait MtlsStorage: Send + Sync {
    /// `None` when the server has no material yet.
    fn read(&self, server_id: i64) -> impl Future<Output = Result<Option<ServerMtls>, String>> + Send;

    /// Must only write when the server has no material, so concurrent first uses converge.
    fn provision(&self, server_id: i64, material: ServerMtls) -> impl Future<Output = Result<(), String>> + Send;
}

/// Per-server mTLS store. Each server (by DB id) owns an isolated CA plus its
/// panel-client and agent-server identities, persisted through [`MtlsStorage`]. Generated once (when NULL) and reused forever, so a
/// server's trust is stable across restarts and never shared with any other
/// server.
pub struct MtlsCaStore<S> {
    storage: S,
}

/// Paths of the per-server files written under `dir/server-{id}/`.
pub struct ServerMtlsPaths {
    pub dir: std::path::PathBuf,
    pub ca_cert: std::path::PathBuf,
    pub agent_cert: std::path::PathBuf,
    pub agent_key: std::path::PathBuf,
    pub panel_cert: std::path::PathBuf,
    pub panel_key: std::path::PathBuf,
}

impl<S: MtlsStorage> MtlsCaStore<S> {
    pub fn new(storage: S) -> Self {
        Self { storage }
    }

    /// Returns the server's persisted mTLS set, generating and storing it once
    /// on first use. A concurrent first-boot writer is de-duped by the
    /// storage guard and a re-read.
    pub async fn load_or_create(&self, server_id: i64, agent_sans: &[String]) -> Result<ServerMtls, String> {
        if let Some(existing) = self.storage.read(server_id).await? {
            return Ok(existing);
        }
        self.storage
            .provision(server_id, generate_server_mtls(agent_sans)?)
            .await?;
        self.storage
            .read(server_id)
            .await?
            .ok_or_else(|| format!("server {server_id} not found while persisting mtls"))
    }

    /// Writes the server's cert files under `base_dir/server-{id}/` (0600) for
    /// mounting/distribution and returns their paths.
    pub fn write_files(
        &self,
        server_id: i64,
        base_dir: &std::path::Path,
        material: &ServerMtls,
    ) -> Result<ServerMtlsPaths, String> {
        let dir = base_dir.join(format!("server-{server_id}"));
        std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        let paths = ServerMtlsPaths {
            ca_cert: dir.join("ca.crt"),
            agent_cert: dir.join("agent.crt"),
            agent_key: dir.join("agent.key"),
            panel_cert: dir.join("panel-client.crt"),
            panel_key: dir.join("panel-client.key"),
            dir,
        };
        write_secret(&paths.ca_cert, &material.ca_cert)?;
        write_secret(&paths.agent_cert, &material.agent_cert)?;
        write_secret(&paths.agent_key, &material.agent_key)?;
        write_secret(&paths.panel_cert, &material.panel_cert)?;
        write_secret(&paths.panel_key, &material.panel_key)?;
        Ok(paths)
    }

    /// Load-or-create the server's material and write its files in one call.
    pub async fn ensure_server(
        &self,
        server_id: i64,
        base_dir: &std::path::Path,
        agent_sans: &[String],
    ) -> Result<ServerMtlsPaths, String> {
        let material = self.load_or_create(server_id, agent_sans).await?;
        self.write_files(server_id, base_dir, &material)
    }

    /// Deletes `server-{id}/` from `OPENOXIDE_MTLS_DIR` after the server row
    /// is removed — without this the private key material for deleted servers
    /// lingers on disk forever.
    pub fn remove_server_files(&self, server_id: i64) {
        let base_dir = std::env::var("OPENOXIDE_MTLS_DIR").unwrap_or_else(|_| "/app/data/mtls".to_string());
        let dir = std::path::Path::new(&base_dir).join(format!("server-{server_id}"));
        if dir.exists()
            && let Err(error) = std::fs::remove_dir_all(&dir)
        {
            tracing::warn!(%error, path = %dir.display(), "could not remove server mtls files");
        }
    }
}

#[cfg(test)]
#[path = "mtls_test.rs"]
mod tests;
