use super::super::DockerError;
use crate::ssh::RusshSession;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::UnixStream;
use tokio::sync::OnceCell;

/// A connection to the Engine API.
pub trait DockerIo: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> DockerIo for T {}

/// Where the daemon socket is.
#[derive(Clone)]
pub enum DockerSocket {
    Unix(String),
    /// A socket on an SSH host, reached through a `direct-streamlocal` channel per connection.
    Ssh {
        session: Arc<OnceCell<RusshSession>>,
        path: String,
    },
}

impl DockerSocket {
    pub(crate) async fn connect(&self) -> Result<Box<dyn DockerIo>, DockerError> {
        match self {
            Self::Unix(path) => UnixStream::connect(path)
                .await
                .map(|stream| Box::new(stream) as Box<dyn DockerIo>)
                .map_err(|e| DockerError::Docker(format!("docker socket {path}: {e}"))),
            Self::Ssh { session, path } => {
                let session = session
                    .get()
                    .ok_or_else(|| DockerError::Docker("the SSH session is not connected".into()))?;
                let channel = session
                    .channel_open_direct_streamlocal(path.clone())
                    .await
                    .map_err(|e| DockerError::Docker(format!("docker socket {path} over SSH: {e}")))?;
                Ok(Box::new(channel.into_stream()))
            }
        }
    }
}

impl std::fmt::Debug for DockerSocket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unix(path) => f.debug_tuple("Unix").field(path).finish(),
            Self::Ssh { path, .. } => f.debug_struct("Ssh").field("path", path).finish_non_exhaustive(),
        }
    }
}
