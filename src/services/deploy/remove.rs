//! Takes a deleted service off its host. Data (database files, volumes, files a stack wrote beside
//! its compose file) stays unless the caller asks for it to go.

use std::time::Duration;

use os::OsCli;
use os::docker::DockerCli;
use os::docker::query::filter::{ImageFilter, VolumeFilter};

use super::plan::{compose_plan, container_name, data_dir};
use super::stack;
use crate::jobs::deploy_log::DeployLog;
use crate::models::{Service, ServiceKind};
use crate::services::server_executor::ServerExecutor;

const TIMEOUT: Duration = Duration::from_secs(180);

/// Fails only while something may still be running; leftover files are reported as warnings.
pub async fn remove_from_host(
    service: &Service,
    executor: &ServerExecutor,
    remove_volumes: bool,
) -> Result<Vec<String>, String> {
    let docker = executor.docker(TIMEOUT);
    if service.on_swarm() && service.kind != ServiceKind::Compose {
        remove_swarm_stack(&docker, service, executor, remove_volumes).await?;
    } else if service.kind == ServiceKind::Compose {
        remove_compose(&docker, service, remove_volumes).await?;
    } else {
        let name = container_name(service.id);
        for container in [format!("{name}-previous"), name] {
            let mut remove = docker.container(&container).remove().force();
            // Anonymous volumes an image declares for itself.
            if remove_volumes {
                remove = remove.volumes();
            }
            remove
                .run()
                .await
                .map_err(|error| format!("removing {container} failed: {error}"))?;
        }
    }

    let mut warnings = Vec::new();
    if service.kind == ServiceKind::App
        && let Err(error) = remove_build_artifacts(&docker, &container_name(service.id)).await
    {
        warnings.push(error);
    }
    if let Err(error) = remove_files(service, executor, remove_volumes).await {
        warnings.push(error);
    }
    Ok(warnings)
}

/// `stack rm` and the Docker configs the deploy created, waiting for the tasks and network to go.
async fn remove_swarm_stack(
    docker: &DockerCli,
    service: &Service,
    executor: &ServerExecutor,
    remove_volumes: bool,
) -> Result<(), String> {
    let stack = super::swarm::stack_name(service.id as i64);
    stack::remove_previous(docker, &stack, &mut DeployLog::new(0, Vec::new())).await?;
    let configs = docker
        .configs()
        .list()
        .run_json()
        .await
        .map_err(|error| format!("listing Docker configs failed: {error}"))?;
    for config in configs
        .into_iter()
        .filter(|config| config.name.starts_with(&format!("{stack}-file-")))
    {
        docker
            .configs()
            .remove(&config.name)
            .run()
            .await
            .map_err(|error| format!("removing Docker config {} failed: {error}", config.name))?;
    }
    let host = executor.command_executor().await?;
    OsCli::new(&host)
        .dir_api()
        .dir(crate::services::swarm_stacks::stack_file(&stack).trim_end_matches("/stack.yml"))
        .delete()
        .run()
        .await
        .map_err(|error| format!("removing the stack directory failed: {error}"))?;
    // Node-local volumes are on the pinned node, which this call cannot reach; the caller's file removal covers the manager.
    let _ = remove_volumes;
    Ok(())
}

async fn remove_compose(docker: &DockerCli, service: &Service, remove_volumes: bool) -> Result<(), String> {
    let project = compose_plan(service, "")?.project;
    stack::remove_previous(docker, &project, &mut DeployLog::new(0, Vec::new())).await?;
    docker
        .compose()
        .down()
        .project(&project)
        .remove_orphans()
        .run()
        .await
        .map_err(|error| format!("docker compose down failed: {error}"))?;
    if !remove_volumes {
        return Ok(());
    }
    for label in ["com.docker.compose.project", "com.docker.stack.namespace"] {
        let volumes = docker
            .volumes()
            .list()
            .filter(VolumeFilter::label(label, &project))
            .list()
            .await
            .map_err(|error| format!("listing volumes failed: {error}"))?;
        for volume in volumes {
            docker
                .volumes()
                .rm(&volume.name)
                .run()
                .await
                .map_err(|error| format!("removing volume {} failed: {error}", volume.name))?;
        }
    }
    Ok(())
}

/// The images built for a service and the caches Heroku and Paketo builds leave per image.
async fn remove_build_artifacts(docker: &DockerCli, repository: &str) -> Result<(), String> {
    let images = docker
        .images()
        .list()
        .filter(ImageFilter::reference(repository))
        .list()
        .await
        .map_err(|error| format!("listing images failed: {error}"))?;
    for image in images {
        let tag = format!("{}:{}", image.repository, image.tag);
        docker
            .images()
            .rm(&tag)
            .run()
            .await
            .map_err(|error| format!("removing image {tag} failed: {error}"))?;
    }
    let caches = docker
        .volumes()
        .list()
        .filter(VolumeFilter::Name(format!("pack-cache-library_{repository}_")))
        .list()
        .await
        .map_err(|error| format!("listing build caches failed: {error}"))?;
    for cache in caches {
        docker
            .volumes()
            .rm(&cache.name)
            .run()
            .await
            .map_err(|error| format!("removing build cache {} failed: {error}", cache.name))?;
    }
    Ok(())
}

async fn remove_files(service: &Service, executor: &ServerExecutor, remove_volumes: bool) -> Result<(), String> {
    let id = service.id;
    let mut paths = vec![format!("/opt/openoxide/mounts/{id}")];
    let mut emptied = None;
    match service.kind {
        ServiceKind::App => paths.push(format!("/opt/openoxide/apps/{id}")),
        ServiceKind::Compose => {
            let dir = compose_plan(service, "")?.dir;
            if remove_volumes {
                paths.push(dir);
            } else {
                paths.extend(["docker-compose.yml", ".env", "files", "repo"].map(|name| format!("{dir}/{name}")));
                emptied = Some(dir);
            }
        }
        ServiceKind::Database => {
            if remove_volumes {
                let data = data_dir(id);
                paths.extend(data.strip_suffix("/data").map(str::to_string));
            }
        }
    }

    let host = executor.command_executor().await?;
    let cli = OsCli::new(&host);
    for path in &paths {
        cli.dir_api()
            .dir(path.as_str())
            .delete()
            .run()
            .await
            .map_err(|error| format!("removing {path} failed: {error}"))?;
    }
    if let Some(dir) = emptied {
        // Refuses a directory that still holds data the stack wrote, which is the point.
        let _ = cli.dir_api().dir(dir.as_str()).remove_if_empty().run().await;
    }
    Ok(())
}
