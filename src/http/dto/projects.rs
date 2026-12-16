use serde::Serialize;

use crate::models::{Project, Service, ServiceKind, ServiceStatus};

#[laravel::input]
#[validate(authenticated)]
pub struct SaveProject {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(max_length(1000))]
    pub description: Option<String>,
    #[serde(default)]
    pub tag_ids: Vec<u64>,
    #[serde(default)]
    pub tag_names: Vec<String>,
}

#[derive(Serialize)]
pub struct ProjectCardView {
    #[serde(flatten)]
    pub project: Project,
    pub service_summaries: Vec<ServiceSummary>,
}

/// Only what a project card draws, so service configuration never reaches the list page.
#[derive(Serialize)]
pub struct ServiceSummary {
    pub id: u64,
    pub name: String,
    pub kind: ServiceKind,
    pub status: ServiceStatus,
    pub db_kind: Option<String>,
    pub image: Option<String>,
    pub template_id: Option<String>,
    pub template_logo: Option<String>,
    pub runtime: Option<String>,
}

impl From<Service> for ServiceSummary {
    fn from(service: Service) -> Self {
        Self {
            id: service.id,
            name: service.name,
            kind: service.kind,
            status: service.status,
            db_kind: service.db_kind,
            image: service.image,
            template_id: service.template_id,
            template_logo: service.template_logo,
            runtime: service.runtime,
        }
    }
}
