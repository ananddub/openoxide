use laravel::http::StatusCode;
use laravel::model::update;
use laravel::prelude::*;

use crate::http::dto::errors::ApiError;
use crate::models::{InAppNotification, User};

/// Marks every unread notification as read.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<StatusCode> {
    update!(InAppNotification::query()
        .filter(InAppNotification::user_id.eq(user.id) & InAppNotification::read_at.is_null()) {
        read_at: Some(laravel::now()),
        updated_at: laravel::now(),
    })
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn update(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<StatusCode> {
    let mut notification = InAppNotification::query()
        .filter(InAppNotification::id.eq(id) & InAppNotification::user_id.eq(user.id))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;
    if notification.read_at.is_none() {
        update!(notification {
            read_at: Some(laravel::now()),
        })
        .await?;
    }

    Ok(StatusCode::NO_CONTENT)
}
