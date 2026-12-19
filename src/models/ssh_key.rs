use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Server, User, can_use};

#[model]
pub struct SshKey {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub is_local: Option<bool>,
    pub name: String,
    pub public_key: String,
    #[serde(skip)]
    pub private_key_encrypted: Encrypted<String>,
    pub fingerprint: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many]
    pub servers: HasMany<Server>,
}

pub struct SshKeyPolicy;

#[policy]
impl SshKeyPolicy {
    /// Shows the private half, so never for the Host's internal key.
    pub fn view(user: &User, key: &SshKey) -> bool {
        can_use(user, key.user_id, key.workspace_id) && key.is_local != Some(true)
    }

    /// Connecting with a server's assigned key, which for the Host is the internal one.
    pub fn connect(user: &User, key: &SshKey) -> bool {
        can_use(user, key.user_id, key.workspace_id)
    }

    pub fn update(user: &User, key: &SshKey) -> bool {
        can_use(user, key.user_id, key.workspace_id) && key.is_local != Some(true)
    }

    pub fn delete(user: &User, key: &SshKey) -> bool {
        can_use(user, key.user_id, key.workspace_id) && key.is_local != Some(true)
    }
}
