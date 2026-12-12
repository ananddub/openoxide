use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;

use crate::http::handlers::system_updates;
use crate::models::User;
use crate::services::update::release;

pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    if !user.is_panel_admin().await? {
        return Err(laravel::abort(403));
    }
    let latest = release::refresh().await?;
    Ok(Json(system_updates::state(&user, latest).await?).into_response())
}
