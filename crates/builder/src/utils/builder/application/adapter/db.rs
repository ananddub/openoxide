use crate::utils::builder::errors::AdapterError;
use crate::utils::builder::repository::{ApplicationRepository, RepositoryError};
use crate::utils::builder::spec::ApplicationSpec;
use std::sync::Arc;

use super::mapper::AppRowWithRelations;

#[derive(Clone)]
pub struct ApplicationSpecAdapter {
    repository: Arc<dyn ApplicationRepository>,
}

impl ApplicationSpecAdapter {
    pub fn new(repository: Arc<dyn ApplicationRepository>) -> Self {
        Self { repository }
    }

    pub async fn load(&self, application_id: i64) -> Result<ApplicationSpec, AdapterError> {
        let app = self.repository.application(application_id).await?;
        let (networks, _) = crate::utils::builder::database_networks::resolve_database_networks(
            self.repository.as_ref(),
            Some(&app.network_ids),
            app.detach_rustploy_network,
        )
        .await
        .map_err(|error| RepositoryError(error.to_string()))?;
        let domains = self.repository.application_domains(application_id).await?;
        let mounts = self.repository.application_mounts(application_id).await?;
        let patches = self.repository.application_patches(application_id).await?;
        let ports = self.repository.application_ports(application_id).await?;
        let redirects = self.repository.application_redirects(application_id).await?;
        let security = self.repository.application_security(application_id).await?;
        let middlewares = self.repository.application_middlewares(application_id).await?;

        let data = AppRowWithRelations {
            app,
            domains,
            mounts,
            patches,
            ports,
            redirects,
            security,
            middlewares,
            networks,
        };
        let mut spec = ApplicationSpec::try_from(data)?;

        // For the AI-Dockerfile strategy, resolve the org's enabled AI provider
        // now (the sync mapper cannot) so the builder can call the model without
        // another lookup.
        if let Some(crate::utils::builder::spec::BuildStrategy::AiDockerfile { provider }) = spec.build.as_mut()
            && provider.is_none()
        {
            *provider = self.repository.application_ai_provider(application_id).await;
        }

        Ok(spec)
    }
}
