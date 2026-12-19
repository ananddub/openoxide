use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Service, User, can_use};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl DeploymentStatus {
    pub const ACTIVE: [Self; 2] = [Self::Queued, Self::Running];

    pub fn is_finished(self) -> bool {
        !Self::ACTIVE.contains(&self)
    }
}

#[model]
pub struct Deployment {
    pub id: u64,
    pub service_id: u64,
    pub commit_sha: Option<String>,
    #[default]
    pub status: DeploymentStatus,
    /// The build log's file, relative to the log root.
    #[serde(skip)]
    pub log_path: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub request_id: Option<String>,
    /// The image a successful application deployment ran, which a rollback starts again.
    pub image_ref: Option<String>,
    /// The pasted compose file a successful stack deployment used.
    #[serde(skip)]
    pub compose_snapshot: Option<String>,
    #[default]
    pub rollbackable: bool,
    pub rollback_of_id: Option<u64>,
    /// `Version.Index` of the Swarm service before this deployment updated it.
    pub swarm_service_version: Option<i64>,
    /// The final `UpdateStatus.State` of a Swarm deployment.
    pub swarm_update_state: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub service: BelongsTo<Service>,
}

impl Deployment {
    /// The build log read from its file.
    pub async fn logs(&self) -> String {
        crate::services::log_files::read(self.log_path.as_deref()).await
    }
}

pub struct DeploymentPolicy;

#[policy]
impl DeploymentPolicy {
    pub fn view(user: &User, deployment: &Deployment) -> bool {
        deployment
            .service
            .try_loaded()
            .and_then(|service| service.project.try_loaded())
            .is_some_and(|project| can_use(user, project.user_id, project.workspace_id))
    }
}
