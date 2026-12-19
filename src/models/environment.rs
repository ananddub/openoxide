use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{Project, Service, User, can_use};

#[model]
pub struct Environment {
    pub id: u64,
    pub project_id: u64,
    pub name: String,
    pub description: Option<String>,
    #[serde(skip)]
    pub env_vars_encrypted: Option<Encrypted<String>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub project: BelongsTo<Project>,
    #[has_many]
    pub services: HasMany<Service>,
}

pub struct EnvironmentPolicy;

#[policy]
impl EnvironmentPolicy {
    pub fn view(user: &User, env: &Environment) -> bool {
        env.project
            .try_loaded()
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
    }

    pub fn update(user: &User, env: &Environment) -> bool {
        env.project
            .try_loaded()
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
    }

    pub fn delete(user: &User, env: &Environment) -> bool {
        env.project
            .try_loaded()
            .is_some_and(|p| can_use(user, p.user_id, p.workspace_id))
    }
}
