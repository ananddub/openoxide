//! Panel-side connection helpers: direct dials and accepted tunnels yield the same client type.

use crate::{AgentServiceClient, TUNNEL_ACK, parse_tunnel_hello};
use hyper_util::rt::TokioIo;
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tonic::metadata::MetadataValue;
use tonic::service::Interceptor;
use tonic::service::interceptor::InterceptedService;
use tonic::transport::{Certificate, Channel, ClientTlsConfig, Endpoint, Identity, Uri};

use crate::tls::ClientMtls;

const HELLO_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HELLO_BYTES: usize = 512;

/// Adds `authorization: Bearer <token>` to every call (no-op without a token).
#[derive(Clone, Debug, Default)]
pub struct Bearer(Option<MetadataValue<tonic::metadata::Ascii>>);

impl Bearer {
    pub fn new(token: Option<&str>) -> Self {
        Self(token.and_then(|t| format!("Bearer {t}").parse().ok()))
    }
}

impl Interceptor for Bearer {
    fn call(&mut self, mut req: tonic::Request<()>) -> Result<tonic::Request<()>, tonic::Status> {
        if let Some(value) = &self.0 {
            req.metadata_mut().insert("authorization", value.clone());
        }
        Ok(req)
    }
}

pub type Client = AgentServiceClient<InterceptedService<Channel, Bearer>>;

/// Connects to a host's listening gRPC endpoint (`http://` or `https://`).
pub async fn connect_direct(endpoint: &str, token: Option<&str>) -> Result<Client, tonic::transport::Error> {
    dial_direct(endpoint, token, None).await
}

/// Like [`connect_direct`] over `https://`, trusting only `mtls.ca_pem` and presenting the panel's
/// client certificate, so a host that requires client auth accepts the call.
pub async fn connect_direct_mtls(
    endpoint: &str,
    token: Option<&str>,
    mtls: &ClientMtls,
) -> Result<Client, tonic::transport::Error> {
    dial_direct(endpoint, token, Some(mtls)).await
}

async fn dial_direct(
    endpoint: &str,
    token: Option<&str>,
    mtls: Option<&ClientMtls>,
) -> Result<Client, tonic::transport::Error> {
    // Other dependencies enable aws-lc-rs too, so rustls cannot pick a process default on its own.
    let _ = tokio_rustls::rustls::crypto::ring::default_provider().install_default();
    let mut endpoint = Endpoint::from_shared(endpoint.to_string())?
        .connect_timeout(Duration::from_secs(10))
        .tcp_nodelay(true)
        .tcp_keepalive(Some(crate::TCP_KEEPALIVE))
        .http2_keep_alive_interval(crate::KEEPALIVE_INTERVAL)
        .keep_alive_timeout(crate::KEEPALIVE_TIMEOUT)
        .keep_alive_while_idle(true);
    if let Some(mtls) = mtls {
        let mut tls = ClientTlsConfig::new()
            .ca_certificate(Certificate::from_pem(&mtls.ca_pem))
            .identity(Identity::from_pem(&mtls.cert_pem, &mtls.key_pem));
        if let Some(domain) = &mtls.domain {
            tls = tls.domain_name(domain.clone());
        }
        endpoint = endpoint.tls_config(tls)?;
    }
    let channel = endpoint.connect().await?;
    Ok(AgentServiceClient::with_interceptor(channel, Bearer::new(token)))
}

/// A dialed-in host that has sent its hello line but has not been answered yet.
pub struct Incoming {
    pub instance_id: String,
    pub token: String,
    /// DNS names on the client certificate the TLS layer verified; empty on plaintext links.
    pub peer_names: Vec<String>,
    stream: Box<dyn Io>,
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

/// Reads the hello line byte by byte (no buffering past the newline, so no HTTP/2 bytes are lost).
pub async fn read_hello<S>(stream: S) -> std::io::Result<Incoming>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    read_hello_boxed(Box::new(stream)).await
}

async fn read_hello_boxed(mut stream: Box<dyn Io>) -> std::io::Result<Incoming> {
    let read = async {
        let mut line = Vec::with_capacity(128);
        let mut byte = [0u8; 1];
        loop {
            if stream.read(&mut byte).await? == 0 || line.len() >= MAX_HELLO_BYTES {
                return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "bad tunnel hello"));
            }
            if byte[0] == b'\n' {
                return Ok(line);
            }
            line.push(byte[0]);
        }
    };
    let line = tokio::time::timeout(HELLO_TIMEOUT, read)
        .await
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "tunnel hello timed out"))??;
    let text = String::from_utf8_lossy(&line);
    let (instance, token) = parse_tunnel_hello(&text)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "not a tunnel hello"))?;
    Ok(Incoming {
        instance_id: instance.to_string(),
        token: token.to_string(),
        peer_names: Vec::new(),
        stream,
    })
}

impl Incoming {
    pub async fn reject(mut self, reason: &str) {
        let _ = self.stream.write_all(format!("ERR {reason}\n").as_bytes()).await;
    }

    /// Acknowledges the host, then speaks gRPC *to* it over the same socket.
    pub async fn accept(mut self) -> Result<Client, Box<dyn std::error::Error + Send + Sync>> {
        self.stream.write_all(format!("{TUNNEL_ACK}\n").as_bytes()).await?;
        let slot = std::sync::Arc::new(Mutex::new(Some(self.stream)));
        let connector = tower::service_fn(move |_: Uri| {
            let taken = slot.lock().expect("lock").take();
            async move {
                taken
                    .map(TokioIo::new)
                    .ok_or_else(|| std::io::Error::other("tunnel connections are single-use"))
            }
        });
        let channel = Endpoint::from_static("http://tunnel.invalid")
            .http2_keep_alive_interval(crate::KEEPALIVE_INTERVAL)
            .keep_alive_timeout(crate::KEEPALIVE_TIMEOUT)
            .keep_alive_while_idle(true)
            .connect_with_connector(connector)
            .await?;
        Ok(AgentServiceClient::with_interceptor(channel, Bearer::new(None)))
    }
}
