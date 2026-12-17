use axum::extract::Request;
use axum::http::{HeaderMap, HeaderName, HeaderValue, header};
use axum::middleware::Next;
use axum::response::Response;

/// Pages and JSON can carry user data, so they are never cached; HTML also gets a CSP.
/// Responses that already set `Cache-Control` (hashed build assets) are left alone.
pub async fn security_headers(request: Request, next: Next) -> Response {
    let mut response = next.run(request).await;
    let kind = content_type(response.headers()).to_owned();
    let html = kind.starts_with("text/html");
    let headers = response.headers_mut();

    if (html || kind.starts_with("application/json")) && !headers.contains_key(header::CACHE_CONTROL) {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, private"));
    }
    if html {
        headers.insert(header::CONTENT_SECURITY_POLICY, content_security_policy());
        headers.insert(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        );
    }
    response
}

fn content_type(headers: &HeaderMap) -> &str {
    headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

/// Inertia ships page data and the Vite preamble inline, hence `'unsafe-inline'` for scripts.
pub fn content_security_policy() -> HeaderValue {
    let dev = cfg!(debug_assertions) || std::env::var_os("OPENOXIDE_DEV_VITE_PROXY").is_some();
    // Vite serves modules and HMR from its own port, which differs from the panel's.
    let vite = if dev {
        " http://localhost:* http://127.0.0.1:*"
    } else {
        ""
    };
    let policy = format!(
        "default-src 'self'; \
         script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'{vite}; \
         style-src 'self' 'unsafe-inline'{vite}; \
         font-src 'self' data:; \
         img-src 'self' data: blob: https://thesvg.org https://cdn.jsdelivr.net https://avatars.githubusercontent.com; \
         connect-src 'self' ws: wss:{vite}; \
         worker-src 'self' blob:; \
         object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'none'"
    );
    HeaderValue::from_str(&policy).expect("the policy is ASCII")
}
