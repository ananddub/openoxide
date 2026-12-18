use serde::Serialize;

use crate::models::{Deployment, DeploymentStatus, ServiceKind};
use crate::services::log_files;

#[derive(Serialize)]
pub struct DeploymentSummary {
    pub id: u64,
    pub service_id: u64,
    pub status: DeploymentStatus,
    pub done: bool,
    pub started_at: Option<laravel::time::Timestamp>,
    pub finished_at: Option<laravel::time::Timestamp>,
}

impl From<Deployment> for DeploymentSummary {
    fn from(d: Deployment) -> Self {
        let done = d.status.is_finished();
        Self {
            id: d.id,
            service_id: d.service_id,
            status: d.status,
            done,
            started_at: d.started_at,
            finished_at: d.finished_at,
        }
    }
}

#[derive(Serialize)]
pub struct DeploymentOperation {
    #[serde(flatten)]
    pub summary: DeploymentSummary,
    pub logs: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<DeploymentError>,
}

#[derive(Serialize)]
pub struct DeploymentError {
    pub code: &'static str,
    pub message: String,
}

impl DeploymentOperation {
    pub async fn load(d: Deployment) -> Self {
        let text = log_files::read(d.log_path.as_deref()).await;
        let logs = (!text.is_empty()).then_some(text);
        let error = (d.status == DeploymentStatus::Failed).then(|| DeploymentError {
            code: "deployment_failed",
            message: logs
                .as_deref()
                .and_then(|logs| logs.lines().find(|line| !line.trim().is_empty()))
                .unwrap_or("Deployment failed.")
                .chars()
                .take(500)
                .collect(),
        });
        Self {
            summary: d.into(),
            logs,
            error,
        }
    }
}

#[laravel::query]
pub struct ListDeploymentsQuery {
    pub max_page_size: Option<u64>,
    pub page_token: Option<String>,
    pub service_id: Option<u64>,
    pub status: Option<DeploymentStatus>,
}

#[laravel::query]
pub struct DeploymentHistoryQuery {
    pub page_token: Option<String>,
    pub status: Option<DeploymentStatus>,
    pub kind: Option<ServiceKind>,
}

#[laravel::query]
pub struct DeploymentLogQuery {
    pub from: Option<usize>,
}

#[laravel::query]
pub struct ClearDeploymentsQuery {
    pub force: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeleteDeployments {
    #[validate(required)]
    pub ids: Vec<u64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeployInput {
    #[validate(max_length(64))]
    pub request_id: Option<String>,
}
