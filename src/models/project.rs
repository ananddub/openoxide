use laravel::auth::policy;
use laravel::model::{BelongsTo, BelongsToMany, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Environment, Service, Tag, User, can_use};

#[model]
pub struct Project {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many]
    pub environments: HasMany<Environment>,
    #[has_many]
    pub services: HasMany<Service>,
    #[belongs_to_many]
    pub tags: BelongsToMany<Tag>,
}

pub struct ProjectPolicy;

#[policy]
impl ProjectPolicy {
    pub fn view(user: &User, project: &Project) -> bool {
        can_use(user, project.user_id, project.workspace_id)
    }

    pub fn update(user: &User, project: &Project) -> bool {
        can_use(user, project.user_id, project.workspace_id)
    }

    pub fn delete(user: &User, project: &Project) -> bool {
        can_use(user, project.user_id, project.workspace_id)
    }
}
