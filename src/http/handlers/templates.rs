use axum::extract::Path;
use axum::response::{IntoResponse, Response};
use laravel::http::{Json, StatusCode};
use laravel::prelude::Query;
use serde::Serialize;

use crate::http::dto::errors::ApiError;
use crate::services::templates;

#[derive(Serialize)]
pub struct TemplateFileResponse {
    pub content: String,
}

fn fetch_failed(error: impl std::fmt::Display) -> laravel::Error {
    ApiError::response(StatusCode::BAD_GATEWAY, "template_fetch_failed", error.to_string())
}

#[laravel::query]
pub struct CatalogQuery {
    pub refresh: Option<bool>,
}

pub async fn index(Query(query): Query<CatalogQuery>) -> laravel::Result<Json<Vec<templates::TemplateMeta>>> {
    if query.refresh == Some(true) {
        templates::refresh().await?;
    }
    let items = templates::list_templates().await.map_err(fetch_failed)?;
    Ok(Json(items))
}

pub async fn show_file(
    Path((template_id, filename)): Path<(String, String)>,
) -> laravel::Result<Json<TemplateFileResponse>> {
    if filename != "docker-compose.yml" && filename != "template.toml" {
        return Err(laravel::abort(404));
    }

    let content = templates::fetch_template_file(&template_id, &filename)
        .await
        .map_err(fetch_failed)?;

    Ok(Json(TemplateFileResponse { content }))
}

pub async fn show_logo(Path((template_id, filename)): Path<(String, String)>) -> laravel::Result<Response> {
    if [&template_id, &filename]
        .iter()
        .any(|segment| matches!(segment.as_str(), "." | "..") || segment.contains(['/', '\\']))
    {
        return Err(laravel::abort(404));
    }

    let logo = templates::fetch_template_logo(&template_id, &filename).await?;
    Ok((
        [
            (
                "content-type",
                logo.header("content-type").unwrap_or("application/octet-stream"),
            ),
            (
                "content-security-policy",
                "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:",
            ),
            ("x-content-type-options", "nosniff"),
            ("cache-control", "private, max-age=3600"),
        ],
        logo.bytes().clone(),
    )
        .into_response())
}
