use laravel::http::Json;
use laravel::prelude::*;
use serde::Serialize;

use crate::models::{InAppNotification, User};

const INBOX_SIZE: u64 = 50;

#[derive(Serialize)]
pub struct Inbox {
    pub unread_count: u64,
    pub results: Vec<InAppNotification>,
}

pub async fn unread_count(user_id: u64) -> laravel::Result<u64> {
    InAppNotification::query()
        .filter(InAppNotification::user_id.eq(user_id) & InAppNotification::read_at.is_null())
        .count()
        .await
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Inbox>> {
    let results = InAppNotification::query()
        .filter(InAppNotification::user_id.eq(user.id))
        .order_by(InAppNotification::id.desc())
        .limit(INBOX_SIZE)
        .get()
        .await?;

    Ok(Json(Inbox {
        unread_count: unread_count(user.id).await?,
        results,
    }))
}
