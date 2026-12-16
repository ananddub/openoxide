//! Outbound dial-out tunnel for hosts the panel cannot reach (NAT, Vagrant, private VMs).
//!
//! The host opens a TCP (optionally TLS) connection to the panel, authenticates with one
//! hello line, then *serves* gRPC on that single connection while the panel acts as the HTTP/2
//! client. Every RPC (including `Invoke` and `PushModule`) works exactly as on a direct
//! connection. When the link drops the host redials with exponential backoff and jitter.

use crate::service::HostService;
use agent_grpc::{AgentServiceServer, TUNNEL_ACK, tunnel_hello};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio_stream::StreamExt;
use tonic::transport::server::Connected;

const DIAL_TIMEOUT: Duration = Duration::from_secs(10);
/// A link that stayed up this long counts as healthy and resets the backoff.
const HEALTHY_AFTER: Duration = Duration::from_secs(30);

#[derive(Clone, Debug)]
pub struct TunnelConfig {
    /// `host:port` of the panel's tunnel listener.
    pub panel_addr: String,
    pub token: String,
    pub instance_id: String,
    pub tls: bool,
    /// Pins the panel's certificate to a private CA and presents this host's identity.
    /// Without it, TLS verifies against the public web roots.
    pub mtls: Option<TunnelMtls>,
}

/// PEM material for a mutually authenticated tunnel.
#[derive(Clone, Debug)]
pub struct TunnelMtls {
    /// The CA that must have signed the panel's certificate; no other root is trusted.
    pub ca_pem: String,
    /// This host's CA-signed `(certificate, key)` presented as the client certificate.
    pub identity: Option<(String, String)>,
    /// Name to verify on the panel's certificate; defaults to the host in `panel_addr`.
    pub server_name: Option<String>,
}

/// Exponential backoff with +-25% jitter: 1s, 2s, 4s ... capped at `max`.
#[derive(Debug, Clone)]
pub struct Backoff {
    base: Duration,
    max: Duration,
    attempt: u32,
    state: u64,
}

impl Backoff {
    pub fn new(base: Duration, max: Duration) -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            ^ (u64::from(std::process::id()) << 32);
        Self::with_seed(base, max, seed | 1)
    }

    pub fn with_seed(base: Duration, max: Duration, seed: u64) -> Self {
        Self {
            base,
            max,
            attempt: 0,
            state: seed | 1,
        }
    }

    fn rand(&mut self) -> u64 {
        // xorshift64*: plenty for jitter.
        self.state ^= self.state >> 12;
        self.state ^= self.state << 25;
        self.state ^= self.state >> 27;
        self.state.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    pub fn next_delay(&mut self) -> Duration {
        let exp = self.base.saturating_mul(1u32 << self.attempt.min(16)).min(self.max);
        self.attempt = self.attempt.saturating_add(1);
        let factor = 0.75 + (self.rand() % 5001) as f64 / 10_000.0; // 0.75 ..= 1.25
        exp.mul_f64(factor)
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }
}

/// Wraps the tunnel socket so the server learns when hyper drops the connection.
pub struct Tracked<T> {
    inner: T,
    _alive: oneshot::Sender<()>,
}

impl<T: AsyncRead + Unpin> AsyncRead for Tracked<T> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for Tracked<T> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}
impl<T> Connected for Tracked<T> {
    type ConnectInfo = ();
    fn connect_info(&self) -> Self::ConnectInfo {}
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

async fn dial(cfg: &TunnelConfig) -> Result<Box<dyn Io>, String> {
    let tcp = tokio::time::timeout(DIAL_TIMEOUT, TcpStream::connect(&cfg.panel_addr))
        .await
        .map_err(|_| "dial timed out".to_string())?
        .map_err(|e| format!("dial {}: {e}", cfg.panel_addr))?;
    agent_grpc::tune_tcp(&tcp);
    let mut io: Box<dyn Io> = if cfg.tls {
        Box::new(tls_wrap(tcp, &cfg.panel_addr, cfg.mtls.as_ref()).await?)
    } else {
        Box::new(tcp)
    };
    io.write_all(tunnel_hello(&cfg.instance_id, &cfg.token).as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    // Read the ack byte-by-byte so no HTTP/2 bytes are swallowed by a buffer.
    let mut line = Vec::with_capacity(8);
    let mut byte = [0u8; 1];
    let read_ack = async {
        loop {
            if io.read_exact_one(&mut byte).await? == 0 || line.len() > 32 {
                return Err(std::io::Error::other("panel closed the tunnel"));
            }
            if byte[0] == b'\n' {
                return Ok(());
            }
            line.push(byte[0]);
        }
    };
    // Under TLS 1.3 a refused client certificate only surfaces here, as an alert on the first read.
    tokio::time::timeout(DIAL_TIMEOUT, read_ack)
        .await
        .map_err(|_| "ack timed out".to_string())?
        .map_err(|e| format!("no ack from panel (a TLS alert here means it refused this host's certificate): {e}"))?;
    if line != TUNNEL_ACK.as_bytes() {
        return Err(format!("panel rejected the tunnel: {}", String::from_utf8_lossy(&line)));
    }
    Ok(io)
}

trait ReadOne {
    async fn read_exact_one(&mut self, byte: &mut [u8; 1]) -> std::io::Result<usize>;
}
impl<T: AsyncRead + Unpin + ?Sized> ReadOne for T {
    async fn read_exact_one(&mut self, byte: &mut [u8; 1]) -> std::io::Result<usize> {
        tokio::io::AsyncReadExt::read(self, byte).await
    }
}

#[cfg(feature = "tls")]
async fn tls_wrap(
    tcp: TcpStream,
    addr: &str,
    mtls: Option<&TunnelMtls>,
) -> Result<tokio_rustls::client::TlsStream<TcpStream>, String> {
    let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
    let host = addr.rsplit_once(':').map_or(addr, |(h, _)| h).trim_matches(['[', ']']);
    let host = mtls.and_then(|m| m.server_name.as_deref()).unwrap_or(host);
    let name = tokio_rustls::rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|e| e.to_string())?;
    let config = match mtls {
        Some(m) => agent_grpc::tls::client_config(
            m.ca_pem.as_bytes(),
            m.identity.as_ref().map(|(c, k)| (c.as_bytes(), k.as_bytes())),
        )?,
        None => tokio_rustls::rustls::ClientConfig::builder()
            .with_root_certificates(tokio_rustls::rustls::RootCertStore::from_iter(
                webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
            ))
            .with_no_client_auth(),
    };
    tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, tcp)
        .await
        .map_err(|e| format!("tls handshake with {addr} (verifying name {host}) failed: {e}"))
}

#[cfg(not(feature = "tls"))]
async fn tls_wrap(_: TcpStream, _: &str, _: Option<&TunnelMtls>) -> Result<TcpStream, String> {
    Err("this build has no TLS support (enable the `tls` feature)".into())
}

/// Serves `svc` over one freshly dialed link until it drops. Returns how long it stayed up.
async fn serve_link(cfg: &TunnelConfig, svc: Arc<HostService>) -> Result<Duration, String> {
    let io = dial(cfg).await?;
    tracing::info!(panel = %cfg.panel_addr, "tunnel established");
    let started = Instant::now();
    let (alive_tx, alive_rx) = oneshot::channel::<()>();
    let incoming = tokio_stream::once(Ok::<_, std::io::Error>(Tracked {
        inner: io,
        _alive: alive_tx,
    }))
    .chain(tokio_stream::pending());
    tonic::transport::Server::builder()
        .http2_keepalive_interval(Some(agent_grpc::KEEPALIVE_INTERVAL))
        .http2_keepalive_timeout(Some(agent_grpc::KEEPALIVE_TIMEOUT))
        .add_service(AgentServiceServer::from_arc(svc))
        .serve_with_incoming_shutdown(incoming, async {
            let _ = alive_rx.await;
        })
        .await
        .map_err(|e| e.to_string())?;
    Ok(started.elapsed())
}

/// Redials forever; stops when `shutdown` resolves.
pub async fn run(cfg: TunnelConfig, svc: Arc<HostService>, shutdown: impl Future<Output = ()>) {
    let mut backoff = Backoff::new(Duration::from_secs(1), Duration::from_secs(60));
    tokio::pin!(shutdown);
    loop {
        let attempt = serve_link(&cfg, svc.clone());
        tokio::select! {
            _ = &mut shutdown => return,
            res = attempt => match res {
                Ok(up) if up >= HEALTHY_AFTER => backoff.reset(),
                Ok(_) => {}
                Err(e) => tracing::warn!(error = %e, "tunnel dial failed"),
            },
        }
        let delay = backoff.next_delay();
        tracing::info!(?delay, "redialing panel");
        tokio::select! {
            _ = &mut shutdown => return,
            _ = tokio::time::sleep(delay) => {}
        }
    }
}

#[cfg(test)]
#[path = "tunnel_test.rs"]
mod tests;
