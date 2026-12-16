use axum::extract::Request;
use axum::extract::ws::WebSocketUpgrade;
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::reverb_proxy::relay_to;

const HMR_PROTOCOL: &str = "vite-hmr";
const PROXIED_HEADERS: [header::HeaderName; 3] = [header::IF_NONE_MATCH, header::IF_MODIFIED_SINCE, header::ACCEPT];
const RESPONSE_HEADERS: [header::HeaderName; 5] = [
    header::CONTENT_TYPE,
    header::CACHE_CONTROL,
    header::ETAG,
    header::LAST_MODIFIED,
    header::VARY,
];

/// Dev only: serves the Vite dev server (`OPENOXIDE_DEV_VITE_PROXY`, e.g. `http://127.0.0.1:5173`) on the
/// panel's own origin, so a single tunnel or reverse proxy to the panel port loads the app, its modules and
/// hot reload. Unset, requests pass through untouched.
pub async fn vite_proxy(request: Request, next: Next) -> Response {
    let Some(upstream) = std::env::var("OPENOXIDE_DEV_VITE_PROXY")
        .ok()
        .map(|url| url.trim_end_matches('/').to_owned())
        .filter(|url| !url.is_empty())
    else {
        return next.run(request).await;
    };

    if is_hmr_socket(request.headers()) {
        return hmr_socket(request, &upstream).await;
    }
    let reads = matches!(*request.method(), Method::GET | Method::HEAD);
    if !reads || !is_vite_path(request.uri().path()) {
        return next.run(request).await;
    }
    fetch(request, &upstream).await
}

fn is_vite_path(path: &str) -> bool {
    [
        "/@vite/",
        "/@react-refresh",
        "/@id/",
        "/@fs/",
        "/resources/",
        "/node_modules/",
    ]
    .iter()
    .any(|prefix| path.starts_with(prefix))
}

fn is_hmr_socket(headers: &HeaderMap) -> bool {
    headers
        .get(header::SEC_WEBSOCKET_PROTOCOL)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|protocols| protocols.split(',').any(|protocol| protocol.trim() == HMR_PROTOCOL))
}

async fn hmr_socket(request: Request, upstream: &str) -> Response {
    let url = format!("ws{}/", upstream.trim_start_matches("http"));
    let (mut parts, _) = request.into_parts();
    match <WebSocketUpgrade as axum::extract::FromRequestParts<()>>::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade
            .protocols([HMR_PROTOCOL])
            .on_upgrade(move |socket| relay_to(socket, url, Some(HMR_PROTOCOL))),
        Err(rejection) => rejection.into_response(),
    }
}

async fn fetch(request: Request, upstream: &str) -> Response {
    let target = request.uri().path_and_query().map_or("/", |target| target.as_str());
    let mut pending = laravel::http::client::get(format!("{upstream}{target}"))
        // A compressed body would need its Content-Encoding forwarded along with it.
        .header("accept-encoding", "identity");
    for name in &PROXIED_HEADERS {
        if let Some(value) = request.headers().get(name).and_then(|value| value.to_str().ok()) {
            pending = pending.header(name.as_str(), value);
        }
    }

    let Ok(reply) = pending.send().await else {
        return (StatusCode::BAD_GATEWAY, "The Vite dev server is not reachable.").into_response();
    };
    let mut response = Response::new(axum::body::Body::from(reply.bytes().clone()));
    *response.status_mut() = reply.status();
    for name in &RESPONSE_HEADERS {
        if let Some(value) = reply.headers().get(name) {
            response.headers_mut().insert(name.clone(), value.clone());
        }
    }
    response
}
