use axum::extract::Request;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message as Upstream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::CloseFrame as UpstreamClose;

/// Serves Reverb's browser WebSocket (`/app/{key}`) on the panel's own port, so only one port needs
/// to be reachable from outside.
pub async fn reverb_proxy(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/app/") || !request.headers().contains_key("upgrade") {
        return next.run(request).await;
    }

    let target = request
        .uri()
        .path_and_query()
        .map_or("/", |target| target.as_str())
        .to_owned();
    let (mut parts, _) = request.into_parts();
    let upgrade =
        match <WebSocketUpgrade as axum::extract::FromRequestParts<()>>::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => upgrade,
            Err(rejection) => return rejection.into_response(),
        };

    upgrade.on_upgrade(move |socket| relay_reverb(socket, target))
}

fn reverb_address() -> String {
    std::env::var("REVERB_INTERNAL_URL")
        .ok()
        .filter(|url| !url.is_empty())
        .and_then(|url| {
            url.split_once("://")
                .map(|(_, address)| address.trim_end_matches('/').to_owned())
        })
        .unwrap_or_else(|| {
            format!(
                "127.0.0.1:{}",
                std::env::var("REVERB_SERVER_PORT").unwrap_or_else(|_| "8080".into())
            )
        })
}

async fn relay_reverb(browser: WebSocket, target: String) {
    relay(browser, format!("ws://{}{target}", reverb_address())).await;
}

/// Pumps frames between a browser socket and the upstream WebSocket at `url` until either side closes.
pub(super) async fn relay(browser: WebSocket, url: String) {
    relay_to(browser, url, None).await;
}

/// Like [`relay`], offering the upstream WebSocket the given subprotocol.
pub(super) async fn relay_to(browser: WebSocket, url: String, protocol: Option<&str>) {
    let Ok(mut request) = url.into_client_request() else {
        return;
    };
    if let Some(protocol) = protocol.and_then(|protocol| protocol.parse().ok()) {
        request.headers_mut().insert("sec-websocket-protocol", protocol);
    }
    let Ok((reverb, _)) = tokio_tungstenite::connect_async(request).await else {
        tracing::warn!("Could not reach the upstream WebSocket for a browser connection");
        return;
    };
    let (mut to_browser, mut from_browser) = browser.split();
    let (mut to_reverb, mut from_reverb) = reverb.split();

    let upstream = async {
        while let Some(Ok(message)) = from_reverb.next().await {
            let message = match message {
                Upstream::Text(text) => Message::Text(text.as_str().into()),
                Upstream::Binary(bytes) => Message::Binary(bytes),
                Upstream::Ping(bytes) => Message::Ping(bytes),
                Upstream::Pong(bytes) => Message::Pong(bytes),
                Upstream::Close(frame) => {
                    let frame = frame.map(|frame| CloseFrame {
                        code: u16::from(frame.code),
                        reason: frame.reason.as_str().into(),
                    });
                    let _ = to_browser.send(Message::Close(frame)).await;
                    break;
                }
                Upstream::Frame(_) => continue,
            };
            if to_browser.send(message).await.is_err() {
                break;
            }
        }
    };
    let downstream = async {
        while let Some(Ok(message)) = from_browser.next().await {
            let message = match message {
                Message::Text(text) => Upstream::Text(text.as_str().into()),
                Message::Binary(bytes) => Upstream::Binary(bytes),
                Message::Ping(bytes) => Upstream::Ping(bytes),
                Message::Pong(bytes) => Upstream::Pong(bytes),
                Message::Close(frame) => {
                    let frame = frame.map(|frame| UpstreamClose {
                        code: frame.code.into(),
                        reason: frame.reason.as_str().into(),
                    });
                    let _ = to_reverb.send(Upstream::Close(frame)).await;
                    break;
                }
            };
            if to_reverb.send(message).await.is_err() {
                break;
            }
        }
    };

    tokio::select! {
        () = upstream => {}
        () = downstream => {}
    }
}
