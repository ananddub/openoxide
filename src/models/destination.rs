use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct Destination {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    #[default]
    pub provider: String,
    pub bucket: String,
    #[default]
    pub region: String,
    pub endpoint: Option<String>,
    pub access_key: String,
    #[serde(skip_serializing)]
    pub secret_access_key: Encrypted<String>,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct DestinationPolicy;

#[policy]
impl DestinationPolicy {
    pub fn view(user: &User, destination: &Destination) -> bool {
        user.id == destination.user_id
    }

    pub fn update(user: &User, destination: &Destination) -> bool {
        user.id == destination.user_id
    }

    pub fn delete(user: &User, destination: &Destination) -> bool {
        user.id == destination.user_id
    }
}
