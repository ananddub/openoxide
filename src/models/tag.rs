use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{User, can_use};

#[model]
pub struct Tag {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub name: String,
    #[default]
    pub color: String,
    pub description: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct TagPolicy;

#[policy]
impl TagPolicy {
    pub fn view(user: &User, tag: &Tag) -> bool {
        can_use(user, tag.user_id, tag.workspace_id)
    }

    pub fn update(user: &User, tag: &Tag) -> bool {
        can_use(user, tag.user_id, tag.workspace_id)
    }

    pub fn delete(user: &User, tag: &Tag) -> bool {
        can_use(user, tag.user_id, tag.workspace_id)
    }
}
