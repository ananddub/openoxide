//! Getting a built image to every node that may run it: push to the service's registry, read the
//! digest the registry assigned, and deploy by digest. Without a registry only one node has the
//! image, so the service is either pinned to it or refused.

use os::docker::DockerCli;

use super::settings::{ModeKind, SwarmSettings};
use crate::jobs::deploy_log::DeployLog;
use crate::services::deploy::plan::DeployPlan;
use crate::services::deploy::registry::RegistryLogin;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Distribution {
    /// The image comes from a registry already (Image, Database and rollback deployments).
    Pulled,
    /// Built here and pushed to `target`.
    Push { target: String },
    /// Built here with nowhere to push: runs only on the build node.
    PinToBuildNode,
}

/// Whether the settings let tasks land on more than the build node.
pub fn spreads_across_nodes(settings: &SwarmSettings, replicas: u64) -> bool {
    match settings.mode_kind() {
        ModeKind::Global | ModeKind::GlobalJob => true,
        _ => settings.effective_replicas(replicas).unwrap_or(1) > 1,
    }
}

/// How a built image reaches the nodes; an error names what the user must configure.
pub fn decide(
    settings: &SwarmSettings,
    replicas: u64,
    built_here: bool,
    push_to: Option<&str>,
) -> Result<Distribution, String> {
    if !built_here {
        return Ok(Distribution::Pulled);
    }
    if let Some(target) = push_to {
        return Ok(Distribution::Push {
            target: target.to_owned(),
        });
    }
    if spreads_across_nodes(settings, replicas) {
        return Err(
            "This service runs on more than one node but its image is built on the manager only. \
             Select a registry for the service so the other nodes can pull it, or run a single replica."
                .into(),
        );
    }
    Ok(Distribution::PinToBuildNode)
}

/// Names the registry a built image will be pushed to.
pub fn attach_registry(plan: &mut DeployPlan, registry: &RegistryLogin) {
    let local = match plan {
        DeployPlan::App { container, .. } => container.image.clone(),
        _ => return,
    };
    if let Some(swarm) = plan.swarm_mut() {
        swarm.push_to = Some(registry.qualify(&local));
    }
}

/// `sha256:...` out of `repo@sha256:...` entries of `RepoDigests`, for the repository of `target`.
pub fn digest_for(repo_digests: &[String], target: &str) -> Option<String> {
    let repository = repository_of(target);
    repo_digests.iter().find_map(|entry| {
        let (repo, digest) = entry.split_once('@')?;
        (repo == repository && digest.starts_with("sha256:")).then(|| digest.to_owned())
    })
}

fn repository_of(image: &str) -> &str {
    let name = image.split('@').next().unwrap_or(image);
    let last_slash = name.rfind('/').map_or(0, |index| index + 1);
    match name[last_slash..].find(':') {
        Some(colon) => &name[..last_slash + colon],
        None => name,
    }
}

/// Tags the local image for the registry, pushes it and returns the digest the registry assigned.
pub async fn push(docker: &DockerCli, local: &str, target: &str, log: &mut DeployLog) -> Result<String, String> {
    log.step(format!("Pushing {target} so every node can pull it")).await;
    docker
        .images()
        .tag(local, target)
        .run()
        .await
        .map_err(|e| format!("docker tag failed: {e}"))?;
    let out = docker
        .images()
        .push(target)
        .run()
        .await
        .map_err(|e| format!("docker push failed: {e}"))?;
    log.output(&out.stdout);
    let inspect = docker
        .images()
        .inspect(target)
        .await
        .map_err(|e| format!("docker image inspect failed: {e}"))?;
    digest_for(&inspect.repo_digests, target)
        .ok_or_else(|| format!("The registry did not report a digest for {target}."))
}
