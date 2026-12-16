//! mTLS configuration for both transports, read from the environment `agent.env` provides.
//!
//! Direct listener: `OPENOXIDE_TLS_CERT` + `OPENOXIDE_TLS_KEY`, plus `OPENOXIDE_TLS_CLIENT_CA` to
//! require the panel's CA-signed client certificate.
//! Tunnel: `OPENOXIDE_TUNNEL_CA` (pins the panel's server certificate), `OPENOXIDE_TUNNEL_CLIENT_CERT`
//! + `OPENOXIDE_TUNNEL_CLIENT_KEY` (this host's identity) and `OPENOXIDE_TUNNEL_SERVER_NAME`.

use crate::tunnel::TunnelMtls;
use std::path::Path;
use tonic::transport::{Certificate, Identity, ServerTlsConfig};

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(Path::new(path)).map_err(|e| format!("read {path}: {e}"))
}

/// Server TLS for the direct listener. A client CA makes client certificates mandatory.
pub fn server_tls_config(cert: &str, key: &str, client_ca: Option<&str>) -> Result<ServerTlsConfig, String> {
    let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
    let mut tls = ServerTlsConfig::new().identity(Identity::from_pem(read(cert)?, read(key)?));
    if let Some(ca) = client_ca {
        tls = tls.client_ca_root(Certificate::from_pem(read(ca)?));
    }
    Ok(tls)
}

/// `None` when no TLS variable is set (plaintext listener); an error when the set is incomplete, so a
/// half-configured host never silently serves without client authentication.
pub fn direct_tls_from_env(get: impl Fn(&str) -> Option<String>) -> Result<Option<ServerTlsConfig>, String> {
    let non_empty = |key: &str| get(key).filter(|v| !v.is_empty());
    let (cert, key, ca) = (
        non_empty("OPENOXIDE_TLS_CERT"),
        non_empty("OPENOXIDE_TLS_KEY"),
        non_empty("OPENOXIDE_TLS_CLIENT_CA"),
    );
    match (cert, key, ca) {
        (Some(cert), Some(key), ca) => server_tls_config(&cert, &key, ca.as_deref()).map(Some),
        (None, None, None) => Ok(None),
        _ => Err("OPENOXIDE_TLS_CERT and OPENOXIDE_TLS_KEY are both required for TLS and client-CA auth".into()),
    }
}

/// Tunnel trust + identity; `None` when `OPENOXIDE_TUNNEL_CA` is unset (public-CA TLS or plaintext).
pub fn tunnel_mtls_from_env(get: impl Fn(&str) -> Option<String>) -> Result<Option<TunnelMtls>, String> {
    let non_empty = |key: &str| get(key).filter(|v| !v.is_empty());
    let Some(ca) = non_empty("OPENOXIDE_TUNNEL_CA") else {
        return Ok(None);
    };
    let identity = match (
        non_empty("OPENOXIDE_TUNNEL_CLIENT_CERT"),
        non_empty("OPENOXIDE_TUNNEL_CLIENT_KEY"),
    ) {
        (Some(cert), Some(key)) => Some((read(&cert)?, read(&key)?)),
        (None, None) => None,
        _ => return Err("OPENOXIDE_TUNNEL_CLIENT_CERT and OPENOXIDE_TUNNEL_CLIENT_KEY go together".into()),
    };
    Ok(Some(TunnelMtls {
        ca_pem: read(&ca)?,
        identity,
        server_name: non_empty("OPENOXIDE_TUNNEL_SERVER_NAME"),
    }))
}
