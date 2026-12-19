use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use sha2::{Digest, Sha256};

use crate::models::User;

#[model]
pub struct ApiToken {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub name: String,
    /// The start of the token, so its owner can tell tokens apart.
    pub prefix: String,
    #[serde(skip)]
    pub token_hash: String,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl ApiToken {
    pub fn hash(token: &str) -> String {
        format!("{:x}", Sha256::digest(token.as_bytes()))
    }
}
