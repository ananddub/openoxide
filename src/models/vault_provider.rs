use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct VaultProvider {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub provider_type: String,
    pub api_url: Option<String>,
    #[serde(skip_serializing)]
    pub auth_token: Encrypted<String>,
    pub namespace: Option<String>,
    pub config_json: Option<String>,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct VaultProviderPolicy;

#[policy]
impl VaultProviderPolicy {
    pub fn view(user: &User, provider: &VaultProvider) -> bool {
        user.id == provider.user_id
    }

    pub fn update(user: &User, provider: &VaultProvider) -> bool {
        user.id == provider.user_id
    }

    pub fn delete(user: &User, provider: &VaultProvider) -> bool {
        user.id == provider.user_id
    }
}
