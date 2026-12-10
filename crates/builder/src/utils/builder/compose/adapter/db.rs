use crate::utils::builder::compose::spec::{ComposeServiceNetworkSpec, ComposeSpec};
use crate::utils::builder::errors::AdapterError;
use crate::utils::builder::repository::{ComposeRepository, NetworkRepository, RepositoryError};
use serde::Deserialize;
use std::sync::Arc;

use super::mapper::ComposeRowWithRelations;

#[derive(Clone)]
pub struct ComposeSpecAdapter {
    repository: Arc<dyn ComposeRepository>,
}

impl ComposeSpecAdapter {
    pub fn new(repository: Arc<dyn ComposeRepository>) -> Self {
        Self { repository }
    }

    pub async fn load(&self, compose_id: i64) -> Result<ComposeSpec, AdapterError> {
        let compose = self.repository.compose(compose_id).await?;
        let service_networks = resolve_service_networks(
            self.repository.as_ref(),
            compose.service_networks.as_deref().unwrap_or(""),
        )
        .await?;
        let domains = self.repository.compose_domains(compose_id).await?;
        let mounts = self.repository.compose_mounts(compose_id).await?;
        let patches = self.repository.compose_patches(compose_id).await?;

        let data = ComposeRowWithRelations {
            compose,
            domains,
            mounts,
            patches,
            service_networks,
        };
        ComposeSpec::try_from(data)
    }
}

#[derive(Deserialize)]
struct RawComposeServiceNetwork {
    service_name: String,
    network_ids: Vec<String>,
    detach_rustploy_network: i64,
}

async fn resolve_service_networks(
    repository: &dyn NetworkRepository,
    raw: &str,
) -> Result<Vec<ComposeServiceNetworkSpec>, RepositoryError> {
    let parsed = serde_json::from_str::<Vec<RawComposeServiceNetwork>>(raw).unwrap_or_default();
    let mut out = Vec::with_capacity(parsed.len());
    for item in parsed {
        let network_ids =
            serde_json::to_string(&item.network_ids).map_err(|error| RepositoryError(error.to_string()))?;
        let (networks, _) = crate::utils::builder::database_networks::resolve_database_networks(
            repository,
            Some(&network_ids),
            item.detach_rustploy_network,
        )
        .await
        .map_err(|error| RepositoryError(error.to_string()))?;
        out.push(ComposeServiceNetworkSpec {
            service_name: item.service_name,
            networks,
        });
    }
    Ok(out)
}
