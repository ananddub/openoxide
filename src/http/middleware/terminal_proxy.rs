use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::http::{HeaderMap, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use laravel::prelude::*;

use super::reverb_proxy::relay;
use crate::models::User;
use crate::services::terminal;

#[laravel::query]
pub struct TerminalTicket {
    pub ticket: Option<String>,
}

/// Serves the browser terminal WebSocket (`/ws/terminal?ticket=…`) on the panel's own port, forwarding
/// it to the loopback-only terminal server. It is a route rather than a global middleware because
/// only routes run after the session has started.
pub async fn terminal_proxy(
    Authenticated(user): Authenticated<User>,
    headers: HeaderMap,
    Query(query): Query<TerminalTicket>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let ticket = query.ticket.unwrap_or_default();
    if !is_same_origin(&headers) || !terminal::is_issued_to(&ticket, user.id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let upgrade = match upgrade {
        Ok(upgrade) => upgrade,
        Err(rejection) => return rejection.into_response(),
    };
    let port = match terminal::ensure_ws_server().await {
        Ok(port) => port,
        Err(error) => {
            tracing::warn!(%error, "Terminal WebSocket server unavailable");
            return StatusCode::BAD_GATEWAY.into_response();
        }
    };

    upgrade.on_upgrade(move |socket| relay(socket, format!("ws://127.0.0.1:{port}/?ticket={ticket}")))
}

/// Browsers always send `Origin` on a WebSocket, and the session cookie alone would let another site
/// on the same domain open one.
fn is_same_origin(headers: &HeaderMap) -> bool {
    let header = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let origin = header(header::ORIGIN).and_then(|origin| origin.parse::<Uri>().ok());

    origin
        .as_ref()
        .and_then(Uri::authority)
        .zip(header(header::HOST))
        .is_some_and(|(origin, host)| origin.as_str().eq_ignore_ascii_case(host))
}
