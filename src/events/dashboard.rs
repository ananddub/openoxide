use laravel::{db, event::Event};
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DashboardScope {
    Projects,
    Services,
    Deployments,
    Servers,
    Certificates,
    Tags,
    SshKeys,
    GitProviders,
    VaultProviders,
    Registries,
    Notifications,
    Schedules,
    Backups,
    AuditLogs,
    Settings,
}

#[derive(Event)]
#[event(broadcast(name = "dashboard.invalidated", private = "user.{user_id}", immediately))]
pub struct DashboardInvalidated {
    user_id: u64,
    pub scope: DashboardScope,
    pub id: Option<u64>,
    pub project_id: Option<u64>,
    pub service_id: Option<u64>,
}

impl DashboardInvalidated {
    pub fn new(user_id: u64, scope: DashboardScope, id: Option<u64>) -> Self {
        Self {
            user_id,
            scope,
            id,
            project_id: None,
            service_id: None,
        }
    }

    pub fn for_project(mut self, project_id: u64) -> Self {
        self.project_id = Some(project_id);
        self
    }

    pub fn for_service(mut self, service_id: u64) -> Self {
        self.service_id = Some(service_id);
        self
    }

    pub async fn after_commit(self) {
        let _ = db::after_commit(async move || {
            if let Err(error) = self.dispatch().await {
                tracing::warn!(%error, "Could not broadcast dashboard invalidation");
            }
            Ok(())
        })
        .await;
    }
}
