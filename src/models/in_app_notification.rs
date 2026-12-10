use laravel::model::{BelongsTo, create, model, update};
use laravel::time::Timestamp;

use crate::models::User;

const MAX_BODY_CHARS: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationLevel {
    Success,
    Error,
    Warning,
}

#[model]
pub struct InAppNotification {
    pub id: u64,
    pub user_id: u64,
    pub level: String,
    pub title: String,
    pub body: String,
    pub url: Option<String>,
    pub read_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl InAppNotification {
    /// Adds to the user's inbox. A failure is logged, never surfaced to the work being reported.
    pub async fn push(user_id: u64, level: NotificationLevel, title: &str, body: &str, url: Option<&str>) {
        let level = match level {
            NotificationLevel::Success => "success",
            NotificationLevel::Error => "error",
            NotificationLevel::Warning => "warning",
        };
        let body: String = body.chars().take(MAX_BODY_CHARS).collect();
        // Something that fails every minute must not fill the inbox, so an unread twin is
        // brought up to date instead of repeated.
        let repeated = update!(Self::query().filter(
            Self::user_id.eq(user_id)
                & Self::title.eq(title)
                & Self::body.eq(body.as_str())
                & Self::read_at.is_null()
        ) {
            created_at: laravel::now(),
            updated_at: laravel::now(),
        })
        .await;
        if matches!(repeated, Ok(count) if count > 0) {
            return;
        }
        let created = create!(InAppNotification {
            user_id: user_id,
            level: level,
            title: title,
            body: body.as_str(),
            url: url,
        })
        .await;
        if let Err(error) = created {
            tracing::warn!(user_id, %error, "could not store the notification");
        }
    }
}
