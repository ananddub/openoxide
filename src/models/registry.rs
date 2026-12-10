use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct Registry {
    pub id: u64,
    pub user_id: u64,
    pub server_id: Option<u64>,
    pub name: String,
    pub registry_url: String,
    pub username: String,
    #[serde(skip_serializing)]
    pub password: Encrypted<String>,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct RegistryPolicy;

#[policy]
impl RegistryPolicy {
    pub fn view(user: &User, registry: &Registry) -> bool {
        user.id == registry.user_id
    }

    pub fn update(user: &User, registry: &Registry) -> bool {
        user.id == registry.user_id
    }

    pub fn delete(user: &User, registry: &Registry) -> bool {
        user.id == registry.user_id
    }
}
