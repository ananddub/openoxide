use axum::extract::Request;
use axum::extract::ws::WebSocketUpgrade;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::reverb_proxy::relay;
use crate::services::terminal;

/// Serves the browser terminal WebSocket (`/ws/terminal?ticket=…`) on the panel's own port, forwarding
/// it to the loopback-only terminal server.
pub async fn terminal_proxy(request: Request, next: Next) -> Response {
    if request.uri().path() != "/ws/terminal" || !request.headers().contains_key("upgrade") {
        return next.run(request).await;
    }

    let query = request.uri().query().unwrap_or_default().to_owned();
    let port = match terminal::ensure_ws_server().await {
        Ok(port) => port,
        Err(error) => {
            tracing::warn!(%error, "Terminal WebSocket server unavailable");
            return axum::http::StatusCode::BAD_GATEWAY.into_response();
        }
    };
    let (mut parts, _) = request.into_parts();
    let upgrade =
        match <WebSocketUpgrade as axum::extract::FromRequestParts<()>>::from_request_parts(&mut parts, &()).await {
            Ok(upgrade) => upgrade,
            Err(rejection) => return rejection.into_response(),
        };

    upgrade.on_upgrade(move |socket| relay(socket, format!("ws://127.0.0.1:{port}/?{query}")))
}
