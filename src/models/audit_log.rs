use laravel::model::{BelongsTo, create, model};
use laravel::time::Timestamp;

use crate::models::User;

#[model]
pub struct AuditLog {
    pub id: u64,
    pub user_id: Option<u64>,
    pub workspace_id: Option<u64>,
    pub user_email: String,
    pub action: String,
    #[default]
    pub category: String,
    pub resource_type: String,
    pub resource_name: Option<String>,
    pub ip_address: Option<String>,
    pub metadata: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<Option<User>>,
}

impl AuditLog {
    pub async fn record(
        user: &User,
        action: &str,
        category: &str,
        resource_type: &str,
        resource_name: Option<&str>,
        metadata: Option<&str>,
    ) {
        let _ = create!(AuditLog {
            user_id: Some(user.id),
            workspace_id: user.active_workspace_id,
            user_email: &user.email,
            action: action,
            category: category,
            resource_type: resource_type,
            resource_name: resource_name.map(str::to_string),
            metadata: metadata.map(str::to_string),
        })
        .await;
    }
}
