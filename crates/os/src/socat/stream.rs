#[cfg(unix)]
use tokio::net::{UnixStream, unix::{OwnedReadHalf, OwnedWriteHalf}};

#[cfg(windows)]
use tokio::io::{Stdin, Stdout};

#[cfg(unix)]
pub struct SocatStream {
    pub reader: OwnedReadHalf,
    pub writer: OwnedWriteHalf,
    pub socket_path: String,
}

#[cfg(windows)]
pub struct SocatStream {
    pub reader: Stdin,
    pub writer: Stdout,
    pub socket_path: String,
}

impl SocatStream {
    #[cfg(unix)]
    pub fn new(stream: UnixStream, socket_path: impl Into<String>) -> Self {
        let (reader, writer) = stream.into_split();
        Self {
            reader,
            writer,
            socket_path: socket_path.into(),
        }
    }

    #[cfg(windows)]
    pub fn new(_socket_path: impl Into<String>) -> Self {
        Self {
            reader: tokio::io::stdin(),
            writer: tokio::io::stdout(),
            socket_path: _socket_path.into(),
        }
    }

    #[cfg(unix)]
    pub fn into_split(self) -> (OwnedReadHalf, OwnedWriteHalf) {
        (self.reader, self.writer)
    }

    #[cfg(windows)]
    pub fn into_split(self) -> (Stdin, Stdout) {
        (self.reader, self.writer)
    }
}
