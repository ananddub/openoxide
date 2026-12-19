use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{User, can_use};
use crate::services::notifications::NotificationChannelConfig;

#[model]
pub struct NotificationChannel {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub name: String,
    pub kind: String,
    pub summary: String,
    #[serde(skip)]
    pub config_encrypted: Encrypted<NotificationChannelConfig>,
    #[default]
    pub is_default: bool,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct NotificationChannelPolicy;

#[policy]
impl NotificationChannelPolicy {
    pub fn view(user: &User, channel: &NotificationChannel) -> bool {
        can_use(user, channel.user_id, channel.workspace_id)
    }

    pub fn update(user: &User, channel: &NotificationChannel) -> bool {
        can_use(user, channel.user_id, channel.workspace_id)
    }

    pub fn delete(user: &User, channel: &NotificationChannel) -> bool {
        can_use(user, channel.user_id, channel.workspace_id)
    }
}
