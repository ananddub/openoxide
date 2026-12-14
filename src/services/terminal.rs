use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio::time::Instant;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request as WsRequest, Response as WsResponse};

use crate::models::Server;
use crate::services::server_executor::{ServerExecutor, Shell};

/// How long the browser has to attach before the ticket and its shell are dropped.
pub const TICKET_TTL: Duration = Duration::from_secs(60);

struct Ticket {
    shell: Shell,
    user_id: u64,
}

static TICKETS: OnceLock<Mutex<HashMap<String, Ticket>>> = OnceLock::new();
static WS_PORT: OnceLock<u16> = OnceLock::new();
static WS_INIT: tokio::sync::OnceCell<u16> = tokio::sync::OnceCell::const_new();

fn tickets() -> MutexGuard<'static, HashMap<String, Ticket>> {
    TICKETS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn issue_ticket(shell: Shell, user_id: u64) -> String {
    let ticket = laravel::str::random(40);
    tickets().insert(ticket.clone(), Ticket { shell, user_id });

    // Taken before spawning so the TTL runs from issue, not from the task's first poll...
    let expires_at = Instant::now() + TICKET_TTL;
    let abandoned = ticket.clone();
    tokio::spawn(async move {
        tokio::time::sleep_until(expires_at).await;
        tickets().remove(&abandoned);
    });

    ticket
}

/// Whether `ticket` is still waiting to be claimed and was issued to `user_id`.
pub fn is_issued_to(ticket: &str, user_id: u64) -> bool {
    tickets().get(ticket).is_some_and(|issued| issued.user_id == user_id)
}

#[derive(Deserialize)]
struct ResizePayload {
    #[serde(rename = "type")]
    kind: String,
    cols: u16,
    rows: u16,
}

fn extract_ticket(uri: &str) -> Option<String> {
    let query = uri.split('?').nth(1)?;
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("ticket=")
            && !val.is_empty()
        {
            return Some(val.to_string());
        }
    }
    None
}

async fn handle_ws_connection(stream: tokio::net::TcpStream) {
    let mut ticket: Option<String> = None;

    let ws_stream = match tokio_tungstenite::accept_hdr_async(stream, |req: &WsRequest, res: WsResponse| {
        ticket = extract_ticket(&req.uri().to_string());
        Ok(res)
    })
    .await
    {
        Ok(ws) => ws,
        Err(err) => {
            tracing::debug!(error = %err, "Terminal WebSocket handshake failed");
            return;
        }
    };

    let Some(ticket_id) = ticket else {
        tracing::warn!("Terminal WS connected without ticket");
        return;
    };

    // Removing the ticket makes it single-use...
    let claimed = tickets().remove(&ticket_id);
    let Some(Ticket { shell: session, .. }) = claimed else {
        tracing::warn!("Terminal WS ticket not found, expired or already claimed");
        return;
    };

    tracing::info!("Terminal WS session attached");

    let (mut ws_tx, mut ws_rx) = ws_stream.split();

    loop {
        tokio::select! {
            chunk = session.read_next() => {
                match chunk {
                    Some(bytes) => {
                        if ws_tx.send(Message::Binary(bytes.into())).await.is_err() {
                            break;
                        }
                    }
                    None => {
                        tracing::info!("Terminal PTY output stream ended");
                        if let Some(code) = session.exit_code() {
                            let notice = format!("\r\n[process exited with code {code}]\r\n");
                            let _ = ws_tx.send(Message::Text(notice.into())).await;
                        }
                        let _ = ws_tx.send(Message::Close(None)).await;
                        break;
                    }
                }
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Binary(bytes))) => {
                        if session.write(&bytes).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(resize) = serde_json::from_str::<ResizePayload>(&text)
                            && resize.kind == "resize"
                        {
                            let _ = session.resize(resize.cols, resize.rows).await;
                        } else if session.write(text.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => {
                        tracing::info!("Terminal WS closed by client");
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Starts the loopback terminal WebSocket server on first use and returns its port. Browsers reach it
/// through the panel's `/ws/terminal` proxy, so it is never exposed on a public interface.
pub async fn ensure_ws_server() -> Result<u16, String> {
    if let Some(&port) = WS_PORT.get() {
        return Ok(port);
    }

    let port = *WS_INIT
        .get_or_try_init(|| async {
            let listener = match TcpListener::bind("127.0.0.1:8001").await {
                Ok(l) => l,
                Err(_) => TcpListener::bind("127.0.0.1:0")
                    .await
                    .map_err(|e| format!("Failed to bind terminal WebSocket server: {e}"))?,
            };
            let port = listener
                .local_addr()
                .map_err(|e| format!("Failed to read WebSocket port: {e}"))?
                .port();

            let _ = WS_PORT.set(port);
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    tokio::spawn(handle_ws_connection(stream));
                }
            });
            Ok::<u16, String>(port)
        })
        .await?;

    Ok(port)
}

/// Opens a PTY on the server — the host's gRPC `Shell` when it is connected, SSH otherwise — and
/// returns the ticket the browser presents to the terminal WebSocket. Only `user_id` can redeem it there.
pub async fn open_session(
    server: &Server,
    user_id: u64,
    cols: u16,
    rows: u16,
    shell: Option<&str>,
) -> Result<(String, u16), String> {
    open_session_for(server, None, user_id, cols, rows, shell).await
}

/// Opens a PTY inside `container` on `server` and returns the WebSocket ticket and port.
pub async fn open_container_session(
    server: &Server,
    container: &str,
    user_id: u64,
    cols: u16,
    rows: u16,
    shell: Option<&str>,
) -> Result<(String, u16), String> {
    open_session_for(server, Some(container), user_id, cols, rows, shell).await
}

async fn open_session_for(
    server: &Server,
    container: Option<&str>,
    user_id: u64,
    cols: u16,
    rows: u16,
    shell: Option<&str>,
) -> Result<(String, u16), String> {
    let executor = ServerExecutor::new(server)?;
    let session = match container {
        Some(name) => executor.container_shell(name, cols, rows, shell).await?,
        None => executor.shell(cols, rows, shell).await?,
    };
    let listening_port = ensure_ws_server().await?;
    tracing::info!(
        server = server.id,
        container = container.unwrap_or(""),
        transport = session.transport(),
        "Terminal session opened"
    );

    Ok((issue_ticket(session, user_id), listening_port))
}
