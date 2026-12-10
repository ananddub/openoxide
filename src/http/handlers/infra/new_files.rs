use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::dto::infra::TraefikFileInput;
use crate::models::{Server, ServerPolicy, User};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Valid(input): Valid<TraefikFileInput>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::update, &server).await?;

    super::write_file(&user, server, &input, true).await?;

    Ok((StatusCode::CREATED, Json(json!({ "ok": true, "path": input.path }))))
}
