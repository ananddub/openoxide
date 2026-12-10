use std::collections::BTreeMap;

use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct GitProvider {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub provider_type: String,
    pub url: Option<String>,
    pub ssh_key_id: Option<u64>,
    #[serde(skip_serializing)]
    pub config_json: Encrypted<BTreeMap<String, String>>,
    pub configured: bool,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct GitProviderPolicy;

#[policy]
impl GitProviderPolicy {
    pub fn view(user: &User, provider: &GitProvider) -> bool {
        user.id == provider.user_id
    }

    pub fn update(user: &User, provider: &GitProvider) -> bool {
        user.id == provider.user_id
    }

    pub fn delete(user: &User, provider: &GitProvider) -> bool {
        user.id == provider.user_id
    }
}
