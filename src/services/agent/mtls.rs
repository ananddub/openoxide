//! mTLS between the panel and `openoxide-host`. One panel-level CA (kept in `Agent::ca_dir`) signs the
//! panel's identity and a per-server agent certificate that carries `agent_identity(server_id)`.
//! Bearer tokens stay on top of this as a second factor.

use std::path::PathBuf;

use agent_grpc::tls::{ClientMtls, TunnelAcceptor};
use platform::utils::mtls::{self, PanelPki};

use super::releases;
use crate::config::agent::Agent;
use crate::models::Server;

/// Where the host keeps its certificates.
pub const REMOTE_DIR: &str = "/etc/openoxide/certs";
pub const REMOTE_CA: &str = "/etc/openoxide/certs/ca.crt";
pub const REMOTE_CERT: &str = "/etc/openoxide/certs/agent.crt";
pub const REMOTE_KEY: &str = "/etc/openoxide/certs/agent.key";

/// Everything one server needs uploaded.
pub struct AgentCerts {
    pub ca_cert: String,
    pub cert: String,
    pub key: String,
}

pub fn enabled() -> bool {
    laravel::config().section::<Agent>().mtls
}

/// The panel CA, loaded once. The load touches files and can wait on a lost publish race, so it
/// runs on the blocking pool: on a runtime thread those waits stall every other task (#69).
async fn pki() -> Result<&'static PanelPki, String> {
    static PKI: tokio::sync::OnceCell<PanelPki> = tokio::sync::OnceCell::const_new();
    PKI.get_or_try_init(|| async {
        let dir = laravel::config().section::<Agent>().ca_dir.clone();
        mtls::load_or_create_blocking(PathBuf::from(dir), panel_sans()).await
    })
    .await
}

/// Names hosts use to reach the panel's tunnel listener; the panel certificate must cover them.
fn panel_sans() -> Vec<String> {
    let mut sans = Vec::new();
    if let Some(address) = releases::tunnel_address() {
        sans.push(
            address
                .rsplit_once(':')
                .map_or(address.as_str(), |(h, _)| h)
                .trim_matches(['[', ']'])
                .to_string(),
        );
    }
    if let Some(host) = releases::host_of(&releases::public_url()) {
        sans.push(host.to_string());
    }
    sans
}

/// TLS for the tunnel listener that rejects any host without a certificate signed by the panel CA.
/// `None` when mTLS is disabled.
pub async fn tunnel_acceptor() -> Result<Option<TunnelAcceptor>, String> {
    if !enabled() {
        return Ok(None);
    }
    let pki = pki().await?;
    TunnelAcceptor::new(&pki.ca_cert, &pki.panel.cert, &pki.panel.key).map(Some)
}

/// The panel's side of a direct `https://` dial. `None` when mTLS is disabled.
pub async fn client_mtls() -> Result<Option<ClientMtls>, String> {
    if !enabled() {
        return Ok(None);
    }
    let pki = pki().await?;
    Ok(Some(ClientMtls {
        ca_pem: pki.ca_cert.clone(),
        cert_pem: pki.panel.cert.clone(),
        key_pem: pki.panel.key.clone(),
        domain: None,
    }))
}

/// A fresh certificate for this server, valid for the names the panel reaches it by. `None` when mTLS is disabled.
pub async fn issue_agent_certs(server: &Server) -> Result<Option<AgentCerts>, String> {
    if !enabled() {
        return Ok(None);
    }
    let pki = pki().await?;
    let mut sans = vec![server.host.clone()];
    if let Some(host) = server.grpc_endpoint.as_deref().and_then(releases::host_of) {
        sans.push(host.to_string());
    }
    let leaf = mtls::sign_agent_leaf(&pki.ca_cert, &pki.ca_key, server.id as i64, &sans)?;
    Ok(Some(AgentCerts {
        ca_cert: pki.ca_cert.clone(),
        cert: leaf.cert,
        key: leaf.key,
    }))
}

/// Lines for `agent.env` that make the host demand client certs on its listener and dial the tunnel with mTLS.
pub fn host_env() -> String {
    format!(
        "OPENOXIDE_TLS_CERT={REMOTE_CERT}\nOPENOXIDE_TLS_KEY={REMOTE_KEY}\nOPENOXIDE_TLS_CLIENT_CA={REMOTE_CA}\n\
         OPENOXIDE_TUNNEL_TLS=1\nOPENOXIDE_TUNNEL_CA={REMOTE_CA}\nOPENOXIDE_TUNNEL_CLIENT_CERT={REMOTE_CERT}\n\
         OPENOXIDE_TUNNEL_CLIENT_KEY={REMOTE_KEY}\n"
    )
}

/// Whether the verified client certificate belongs to `server` (the token already authenticated it).
pub fn peer_matches(server_id: u64, peer_names: &[String]) -> bool {
    let expected = mtls::agent_identity(server_id as i64);
    peer_names.contains(&expected)
}
