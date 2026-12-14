use axum::extract::Request;
use axum::http::{Extensions, HeaderMap, HeaderValue, StatusCode, Version, header};
use axum::middleware::Next;
use axum::response::Response;
use tower_http::compression::{CompressionLayer, Predicate};

/// Only scripts and styles: HTML carries the CSRF token (BREACH), and the app's streams and downloads stay untouched.
pub fn compress_build_assets() -> CompressionLayer<impl Predicate> {
    CompressionLayer::new().compress_when(is_script_or_style)
}

fn is_script_or_style(_: StatusCode, _: Version, headers: &HeaderMap, _: &Extensions) -> bool {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|kind| kind.starts_with("text/javascript") || kind.starts_with("text/css"))
}

pub async fn cache_build_assets(request: Request, next: Next) -> Response {
    // Vite puts a content hash in every file name here, so a cached copy can never go stale.
    let hashed = request.uri().path().starts_with("/build/assets/");
    let mut response = next.run(request).await;
    if hashed && (response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED) {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=31536000, immutable"),
        );
    }
    response
}
