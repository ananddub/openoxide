//! mTLS building blocks shared by the panel and `host_runner`: PEM loading, the panel's tunnel
//! acceptor (which demands a client certificate from the CA) and the panel's direct-dial identity.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::TcpStream;
use tokio_rustls::rustls::crypto::{CryptoProvider, ring};
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use tokio_rustls::rustls::server::WebPkiClientVerifier;
use tokio_rustls::rustls::{ClientConfig, RootCertStore, ServerConfig};
use tokio_rustls::{TlsAcceptor, server::TlsStream};
use x509_parser::extensions::GeneralName;
use x509_parser::prelude::{FromDer, X509Certificate};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);

/// What the panel presents when it dials a host directly: the CA that signed the host's server
/// certificate, and the panel's own CA-signed client identity.
#[derive(Clone, Debug)]
pub struct ClientMtls {
    pub ca_pem: String,
    pub cert_pem: String,
    pub key_pem: String,
    /// Name to verify on the host's certificate when it differs from the endpoint's host.
    pub domain: Option<String>,
}

/// Pinned to ring so the choice never depends on which provider other crates in the build enable.
#[allow(deprecated)] // ring's default provider lacks post-quantum kx; classical groups suffice for the CA-signed links
fn provider() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

pub fn parse_certs(pem: &[u8]) -> Result<Vec<CertificateDer<'static>>, String> {
    let certs = CertificateDer::pem_slice_iter(pem)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("invalid certificate PEM: {e}"))?;
    if certs.is_empty() {
        return Err("no certificate found in PEM".into());
    }
    Ok(certs)
}

pub fn parse_key(pem: &[u8]) -> Result<PrivateKeyDer<'static>, String> {
    PrivateKeyDer::from_pem_slice(pem).map_err(|e| format!("invalid private key PEM: {e}"))
}

/// Trust anchors from a CA PEM (the only roots accepted, so public CAs never vouch for a peer).
pub fn root_store(ca_pem: &[u8]) -> Result<RootCertStore, String> {
    let mut roots = RootCertStore::empty();
    for cert in parse_certs(ca_pem)? {
        roots.add(cert).map_err(|e| format!("bad CA certificate: {e}"))?;
    }
    Ok(roots)
}

/// Client side of a tunnel: trust `ca_pem` only and, when given, present the CA-signed identity.
pub fn client_config(ca_pem: &[u8], identity: Option<(&[u8], &[u8])>) -> Result<ClientConfig, String> {
    let builder = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(root_store(ca_pem)?);
    match identity {
        Some((cert, key)) => builder
            .with_client_auth_cert(parse_certs(cert)?, parse_key(key)?)
            .map_err(|e| format!("client identity: {e}")),
        None => Ok(builder.with_no_client_auth()),
    }
}

/// Panel side of a tunnel: terminates TLS and refuses any peer without a certificate signed by the CA.
#[derive(Clone)]
pub struct TunnelAcceptor(TlsAcceptor);

impl TunnelAcceptor {
    pub fn new(ca_pem: &str, cert_pem: &str, key_pem: &str) -> Result<Self, String> {
        let verifier =
            WebPkiClientVerifier::builder_with_provider(Arc::new(root_store(ca_pem.as_bytes())?), provider())
                .build()
                .map_err(|e| format!("client verifier: {e}"))?;
        let config = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_client_cert_verifier(verifier)
            .with_single_cert(parse_certs(cert_pem.as_bytes())?, parse_key(key_pem.as_bytes())?)
            .map_err(|e| format!("server identity: {e}"))?;
        Ok(Self(TlsAcceptor::from(Arc::new(config))))
    }

    /// Completes the handshake and returns the stream with the DNS names of the verified client certificate.
    pub async fn accept(&self, tcp: TcpStream) -> io::Result<(TlsStream<TcpStream>, Vec<String>)> {
        crate::tune_tcp(&tcp);
        let stream = tokio::time::timeout(HANDSHAKE_TIMEOUT, self.0.accept(tcp))
            .await
            .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "tls handshake timed out"))??;
        let names = stream
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|chain| chain.first())
            .map(|leaf| dns_names(leaf.as_ref()))
            .unwrap_or_default();
        Ok((stream, names))
    }
}

/// `dNSName` subject alternative names of a DER certificate.
pub fn dns_names(der: &[u8]) -> Vec<String> {
    let Ok((_, cert)) = X509Certificate::from_der(der) else {
        return Vec::new();
    };
    let Ok(Some(san)) = cert.subject_alternative_name() else {
        return Vec::new();
    };
    san.value
        .general_names
        .iter()
        .filter_map(|name| match name {
            GeneralName::DNSName(dns) => Some((*dns).to_string()),
            _ => None,
        })
        .collect()
}
