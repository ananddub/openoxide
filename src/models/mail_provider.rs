use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{User, can_use};

#[model]
pub struct MailProvider {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub name: String,
    #[default]
    pub kind: String,
    pub smtp_host: Option<String>,
    #[default]
    pub smtp_port: i32,
    pub username: Option<String>,
    #[serde(skip)]
    pub password_encrypted: Option<Encrypted<String>>,
    #[serde(skip)]
    pub api_key_encrypted: Option<Encrypted<String>>,
    #[default]
    pub encryption: String,
    pub from_address: String,
    pub from_name: Option<String>,
    pub to_addresses: Option<String>,
    #[default]
    pub is_default: bool,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct MailProviderPolicy;

#[policy]
impl MailProviderPolicy {
    pub fn view(user: &User, provider: &MailProvider) -> bool {
        can_use(user, provider.user_id, provider.workspace_id)
    }

    pub fn update(user: &User, provider: &MailProvider) -> bool {
        can_use(user, provider.user_id, provider.workspace_id)
    }

    pub fn delete(user: &User, provider: &MailProvider) -> bool {
        can_use(user, provider.user_id, provider.workspace_id)
    }
}
