//! Minimal HTTP/1.1 client for the Docker Engine socket and loopback services (Traefik API,
//! app health checks). One request per connection, hard time and size limits, body can be
//! streamed so `docker logs -f` style endpoints work under the invocation deadline.

use super::exec::Policy;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

pub const MAX_BODY_BYTES: usize = 1 << 20;
const MAX_HEAD_BYTES: usize = 32 * 1024;

#[derive(Debug, Deserialize)]
pub struct HttpRequest {
    /// Unix socket path (must be listed in `Policy::unix_sockets`) ...
    #[serde(default)]
    pub socket: Option<String>,
    /// ... or a loopback `host:port`.
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default = "get")]
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub body: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
}

fn get() -> String {
    "GET".into()
}

#[derive(Debug)]
pub struct Head {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
}

enum Conn {
    Unix(UnixStream),
    Tcp(TcpStream),
}

impl Conn {
    fn set_timeout(&self, d: Duration) {
        let d = Some(d.max(Duration::from_millis(1)));
        let _ = match self {
            Conn::Unix(s) => s.set_read_timeout(d).and(s.set_write_timeout(d)),
            Conn::Tcp(s) => s.set_read_timeout(d).and(s.set_write_timeout(d)),
        };
    }
}
impl Read for Conn {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Conn::Unix(s) => s.read(buf),
            Conn::Tcp(s) => s.read(buf),
        }
    }
}
impl Write for Conn {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Conn::Unix(s) => s.write(buf),
            Conn::Tcp(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn connect(policy: &Policy, req: &HttpRequest, budget: Duration) -> Result<(Conn, String), String> {
    match (&req.socket, &req.host) {
        (Some(sock), None) => {
            let p = Path::new(sock);
            if !policy.unix_sockets.iter().any(|allowed| allowed == p) {
                return Err(format!("socket `{sock}` is not allow-listed"));
            }
            Ok((
                Conn::Unix(UnixStream::connect(p).map_err(|e| format!("{sock}: {e}"))?),
                "localhost".into(),
            ))
        }
        (None, Some(host)) => {
            let addr = host
                .to_socket_addrs()
                .map_err(|e| format!("{host}: {e}"))?
                .find(|a| a.ip().is_loopback())
                .ok_or_else(|| format!("host `{host}` is not a loopback address"))?;
            Ok((
                Conn::Tcp(TcpStream::connect_timeout(&addr, budget).map_err(|e| format!("{host}: {e}"))?),
                host.clone(),
            ))
        }
        _ => Err("exactly one of `socket` or `host` is required".into()),
    }
}

/// Performs the request, passing body bytes to `on_body` (return `false` to stop early).
/// Returns the response head. `cancelled` is polled between reads.
pub fn request(
    policy: &Policy,
    req: &HttpRequest,
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
    on_body: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<Head, String> {
    if !req.path.starts_with('/') || req.path.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return Err("path must start with `/` and contain no whitespace".into());
    }
    let method = req.method.to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "DELETE" | "HEAD" | "PATCH") {
        return Err(format!("method `{method}` is not allowed"));
    }
    let left = |deadline: Instant| deadline.saturating_duration_since(Instant::now());
    let wanted = req.timeout_ms.map(Duration::from_millis).unwrap_or(left(deadline));
    let deadline = deadline.min(Instant::now() + wanted);
    let (mut conn, host) = connect(policy, req, left(deadline))?;
    conn.set_timeout(left(deadline));

    let body = req.body.as_deref().unwrap_or("");
    let mut head = format!(
        "{method} {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n",
        req.path
    );
    for (k, v) in &req.headers {
        let lower = k.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "connection" | "content-length" | "transfer-encoding"
        ) || k.contains(['\r', '\n', ':'])
            || v.contains(['\r', '\n'])
        {
            continue;
        }
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() || matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");
    conn.write_all(head.as_bytes())
        .and_then(|_| conn.write_all(body.as_bytes()))
        .map_err(|e| format!("write: {e}"))?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    let body_start = loop {
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if raw.len() > MAX_HEAD_BYTES {
            return Err("response head too large".into());
        }
        let n = read_some(&mut conn, &mut buf, deadline, cancelled)?;
        if n == 0 {
            return Err("connection closed before response head".into());
        }
        raw.extend_from_slice(&buf[..n]);
    };
    let text = String::from_utf8_lossy(&raw[..body_start]).into_owned();
    let mut lines = text.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("malformed status line")?;
    let headers: BTreeMap<String, String> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    let chunked = headers
        .get("transfer-encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let leftover = raw[body_start..].to_vec();

    if method != "HEAD" && status != 204 && status != 304 {
        let mut source = Source {
            conn: &mut conn,
            pending: leftover,
            deadline,
            cancelled,
        };
        if chunked {
            decode_chunked(&mut source, on_body)?;
        } else {
            source.pump(on_body)?;
        }
    }
    Ok(Head { status, headers })
}

fn read_some(
    conn: &mut Conn,
    buf: &mut [u8],
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
) -> Result<usize, String> {
    loop {
        if cancelled() {
            return Err("cancelled".into());
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("timeout".into());
        }
        // Short slices so cancellation is noticed promptly.
        conn.set_timeout(left.min(Duration::from_millis(100)));
        match conn.read(buf) {
            Ok(n) => return Ok(n),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(e) => return Err(format!("read: {e}")),
        }
    }
}

struct Source<'a> {
    conn: &'a mut Conn,
    pending: Vec<u8>,
    deadline: Instant,
    cancelled: &'a dyn Fn() -> bool,
}

impl Source<'_> {
    fn fill(&mut self) -> Result<bool, String> {
        let mut buf = [0u8; 16 * 1024];
        let n = read_some(self.conn, &mut buf, self.deadline, self.cancelled)?;
        self.pending.extend_from_slice(&buf[..n]);
        Ok(n > 0)
    }

    fn pump(&mut self, on_body: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), String> {
        loop {
            if !self.pending.is_empty() && !on_body(&std::mem::take(&mut self.pending)) {
                return Ok(());
            }
            if !self.fill()? {
                return Ok(());
            }
        }
    }

    fn take_line(&mut self) -> Result<Option<String>, String> {
        loop {
            if let Some(pos) = self.pending.windows(2).position(|w| w == b"\r\n") {
                let line = String::from_utf8_lossy(&self.pending[..pos]).into_owned();
                self.pending.drain(..pos + 2);
                return Ok(Some(line));
            }
            if self.pending.len() > 1024 || !self.fill()? {
                return Ok(None);
            }
        }
    }
}

fn decode_chunked(src: &mut Source<'_>, on_body: &mut dyn FnMut(&[u8]) -> bool) -> Result<(), String> {
    loop {
        let Some(line) = src.take_line()? else {
            return Ok(());
        };
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "bad chunk size".to_string())?;
        if size == 0 {
            return Ok(());
        }
        let mut remaining = size;
        while remaining > 0 {
            if src.pending.is_empty() && !src.fill()? {
                return Err("connection closed mid-chunk".into());
            }
            let take = remaining.min(src.pending.len());
            let piece: Vec<u8> = src.pending.drain(..take).collect();
            remaining -= take;
            if !on_body(&piece) {
                return Ok(());
            }
        }
        // Trailing CRLF after the chunk data.
        src.take_line()?;
    }
}

/// Buffered convenience: response as `{status, headers, body, truncated}`.
pub fn request_buffered(
    policy: &Policy,
    req: &HttpRequest,
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
) -> Result<serde_json::Value, String> {
    let (head, body, truncated) = request_body(policy, req, deadline, cancelled)?;
    Ok(serde_json::json!({
        "status": head.status,
        "headers": head.headers,
        "body": String::from_utf8_lossy(&body),
        "truncated": truncated,
    }))
}

pub fn request_body(
    policy: &Policy,
    req: &HttpRequest,
    deadline: Instant,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Head, Vec<u8>, bool), String> {
    let mut body = Vec::new();
    let mut truncated = false;
    let head = request(policy, req, deadline, cancelled, &mut |data| {
        let room = MAX_BODY_BYTES.saturating_sub(body.len());
        body.extend_from_slice(&data[..data.len().min(room)]);
        truncated |= data.len() > room;
        !truncated
    })?;
    Ok((head, body, truncated))
}

#[cfg(test)]
#[path = "http_test.rs"]
mod tests;
