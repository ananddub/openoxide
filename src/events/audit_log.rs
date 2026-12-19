use laravel::event::Event;

use crate::models::User;

#[derive(Event)]
pub struct AuditRecorded {
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub user_email: String,
    pub action: String,
    pub category: String,
    pub resource_type: String,
    pub resource_name: Option<String>,
    pub metadata: Option<String>,
}

impl AuditRecorded {
    pub async fn emit(
        user: &User,
        action: &str,
        category: &str,
        resource_type: &str,
        resource_name: Option<&str>,
        metadata: Option<&str>,
    ) {
        let _ = Self {
            user_id: user.id,
            workspace_id: user.active_workspace_id,
            user_email: user.email.clone(),
            action: action.to_string(),
            category: category.to_string(),
            resource_type: resource_type.to_string(),
            resource_name: resource_name.map(str::to_string),
            metadata: metadata.map(str::to_string),
        }
        .dispatch()
        .await;
    }
}
