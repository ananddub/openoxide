use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct Tag {
    pub id: u64,
    pub user_id: u64,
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
        user.id == tag.user_id
    }

    pub fn update(user: &User, tag: &Tag) -> bool {
        user.id == tag.user_id
    }

    pub fn delete(user: &User, tag: &Tag) -> bool {
        user.id == tag.user_id
    }
}
