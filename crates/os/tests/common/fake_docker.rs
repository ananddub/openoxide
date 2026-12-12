//! Just enough of the Engine API for one interactive exec. The "shell" echoes its input, and
//! `exit` closes the stream.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{UnixListener, UnixStream};

#[derive(Clone, Default)]
pub struct FakeExec {
    /// Every request as `METHOD path body`.
    pub requests: Arc<Mutex<Vec<String>>>,
    /// Pid and container id that `inspect` reports; the exec is running while the pid is alive.
    pub process: Option<(u32, String)>,
    pub exit_code: i32,
}

impl FakeExec {
    pub fn serve(&self, directory: &Path) -> PathBuf {
        let path = directory.join("docker.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let fake = self.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                tokio::spawn(fake.clone().handle(stream));
            }
        });
        path
    }

    pub fn requested(&self, prefix: &str) -> bool {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .any(|seen| seen.starts_with(prefix))
    }

    /// The body of the first request whose `METHOD path ` starts with `prefix`.
    pub fn body(&self, prefix: &str) -> String {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .find_map(|seen| seen.strip_prefix(prefix))
            .unwrap_or_default()
            .to_string()
    }

    fn running(&self) -> bool {
        self.process.as_ref().is_some_and(|(pid, _)| {
            std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .is_ok_and(|stat| !stat.rsplit(')').next().unwrap_or_default().starts_with(" Z"))
        })
    }

    async fn handle(self, mut stream: UnixStream) {
        let mut raw = Vec::new();
        let (head, body) = loop {
            let mut buffer = [0; 4096];
            let Ok(read @ 1..) = stream.read(&mut buffer).await else {
                return;
            };
            raw.extend_from_slice(&buffer[..read]);
            let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") else {
                continue;
            };
            let head = String::from_utf8_lossy(&raw[..end]).to_ascii_lowercase();
            let length = head
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            if raw.len() >= end + 4 + length {
                break (
                    String::from_utf8_lossy(&raw[..end]).into_owned(),
                    String::from_utf8_lossy(&raw[end + 4..]).into_owned(),
                );
            }
        };
        let request = head.lines().next().unwrap_or_default().trim_end_matches(" HTTP/1.1");
        self.requests.lock().unwrap().push(format!("{request} {body}"));

        if request.contains("/start") {
            let upgraded = "HTTP/1.1 101 UPGRADED\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\r\n$ ";
            if stream.write_all(upgraded.as_bytes()).await.is_err() {
                return;
            }
            let mut buffer = [0; 4096];
            while let Ok(read @ 1..) = stream.read(&mut buffer).await {
                if buffer[..read].starts_with(b"exit") || stream.write_all(&buffer[..read]).await.is_err() {
                    return;
                }
            }
            return;
        }
        let (status, reply) = if request.ends_with("/version") {
            ("200 OK", r#"{"ApiVersion":"1.45"}"#.to_string())
        } else if request.contains("/containers/missing/") {
            (
                "404 Not Found",
                r#"{"message":"No such container: missing"}"#.to_string(),
            )
        } else if request.ends_with("/exec") {
            ("201 Created", r#"{"Id":"e1"}"#.to_string())
        } else if request.contains("/json") {
            let (pid, container) = self.process.clone().unwrap_or_default();
            let running = self.running();
            let code = if running {
                "null".to_string()
            } else {
                self.exit_code.to_string()
            };
            (
                "200 OK",
                serde_json::json!({"Running": running, "Pid": pid, "ContainerID": container})
                    .to_string()
                    .replace('}', &format!(r#","ExitCode":{code}}}"#)),
            )
        } else {
            ("200 OK", String::new())
        };
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
    }
}
