use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::services::update;

/// While an update is unproven its database may still be restored, so nothing may be written to it.
pub async fn update_hold(request: Request, next: Next) -> Response {
    let reads = matches!(*request.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if reads || !update::store().is_held() {
        return next.run(request).await;
    }

    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "15")],
        "The panel is updating; try again shortly.",
    )
        .into_response()
}
