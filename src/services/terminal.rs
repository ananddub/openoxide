use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::net::TcpListener;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request as WsRequest, Response as WsResponse};

use crate::models::Server;
use crate::services::server_executor::{ServerExecutor, Shell};

static TICKETS: OnceLock<Mutex<HashMap<String, Shell>>> = OnceLock::new();
static WS_PORT: OnceLock<u16> = OnceLock::new();
static WS_INIT: tokio::sync::OnceCell<u16> = tokio::sync::OnceCell::const_new();
static SEQ: AtomicU64 = AtomicU64::new(1);

fn tickets() -> &'static Mutex<HashMap<String, Shell>> {
    TICKETS.get_or_init(|| Mutex::new(HashMap::new()))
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

    let session = tickets().lock().unwrap_or_else(|e| e.into_inner()).remove(&ticket_id);

    let Some(session) = session else {
        tracing::warn!(ticket = %ticket_id, "Terminal WS ticket not found or already claimed");
        return;
    };

    tracing::info!(ticket = %ticket_id, "Terminal WS session attached");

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
/// returns the ticket the browser presents to the terminal WebSocket.
pub async fn open_session(server: &Server, cols: u16, rows: u16, shell: Option<&str>) -> Result<(String, u16), String> {
    open_session_for(server, None, cols, rows, shell).await
}

/// Opens a PTY inside `container` on `server` and returns the WebSocket ticket and port.
pub async fn open_container_session(
    server: &Server,
    container: &str,
    cols: u16,
    rows: u16,
    shell: Option<&str>,
) -> Result<(String, u16), String> {
    open_session_for(server, Some(container), cols, rows, shell).await
}

async fn open_session_for(
    server: &Server,
    container: Option<&str>,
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

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let ticket = format!("term-{}-{ts}", SEQ.fetch_add(1, Ordering::Relaxed));

    tickets()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(ticket.clone(), session);

    Ok((ticket, listening_port))
}
