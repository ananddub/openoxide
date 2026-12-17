//! Compose services of type `STACK`, which run as Swarm services rather than containers.

use std::time::Duration;

use os::docker::DockerCli;
use os::docker::query::filter::ContainerFilter;
use os::exec::ExecError;

use super::plan::ComposePlan;
use super::secrets::parse_env_pairs;
use crate::jobs::deploy_log::DeployLog;

/// The `.env` text as process variables.
pub fn stack_env(env_file: &str) -> Vec<(String, String)> {
    parse_env_pairs(env_file)
        .into_iter()
        .filter(|(key, _)| {
            key.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
        .collect()
}

/// Removes the stack left behind when a service switches to `docker compose`, whose network has the
/// same name. A host outside a Swarm has none.
pub(super) async fn remove_previous(docker: &DockerCli, stack: &str, log: &mut DeployLog) -> Result<(), String> {
    let prefix = format!("{stack}_");
    let belongs = |names: &[String]| names.iter().any(|name| name.starts_with(&prefix));
    if stack_services(docker, stack).await.is_ok_and(|names| belongs(&names)) {
        log.step(format!("Removing the Swarm stack {stack}")).await;
        docker
            .stacks()
            .remove(stack)
            .run()
            .await
            .map_err(|e| format!("docker stack rm failed: {e}"))?;
        // Swarm tears down tasks and networks after the command returns.
        for _ in 0..30 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if stack_containers(docker, stack, None)
                .await
                .is_ok_and(|names| !belongs(&names))
            {
                break;
            }
        }
    }
    Ok(())
}

/// `docker compose up` reuses an existing container as-is, so one still attached to a network that
/// was deleted and recreated under the same name fails with this daemon error.
pub fn is_stale_network_error(message: &str) -> bool {
    message.contains("Could not attach to network") && message.contains("not found")
}

pub(super) async fn deploy(docker: &DockerCli, plan: &ComposePlan, log: &mut DeployLog) -> Result<(), String> {
    // Containers and networks left by `docker compose` would clash with the stack's.
    docker
        .compose()
        .down()
        .project(&plan.project)
        .run()
        .await
        .map_err(|e| format!("docker compose down failed: {e}"))?;
    log.step(format!("Running docker stack deploy {}", plan.project)).await;
    let mut deploy = docker
        .stacks()
        .deploy(&plan.project)
        .compose_file(&plan.file)
        .prune()
        .with_registry_auth()
        .flags(plan.command.iter().cloned());
    for (key, value) in stack_env(&plan.env_file) {
        deploy = deploy.env(key, value);
    }
    let out = deploy
        .run()
        .await
        .map_err(|e| format!("docker stack deploy failed: {e}"))?;
    log.output(&out.stdout);
    log.output(&out.stderr);

    log.step("Service status").await;
    match docker.stacks().services(&plan.project).run().await {
        Ok(out) => log.output(&out.stdout),
        Err(error) => log.output(&format!("Could not read service status: {error}")),
    }
    log.step("Stack deployed; Swarm starts its tasks in the background")
        .await;
    Ok(())
}

/// The Swarm service names (`{stack}_{service}`) of a deployed stack.
pub async fn stack_services(docker: &DockerCli, stack: &str) -> Result<Vec<String>, ExecError> {
    let out = docker.stacks().services(stack).format("{{.Name}}").run().await?;
    Ok(out
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// Restarts every task in place, as `compose restart` does for containers.
pub async fn restart_stack(docker: &DockerCli, stack: &str) -> Result<(), ExecError> {
    for name in stack_services(docker, stack).await? {
        docker.services().update(name).force().run().await?;
    }
    Ok(())
}

pub async fn stack_logs(docker: &DockerCli, stack: &str, lines: usize) -> Result<String, ExecError> {
    let mut logs = String::new();
    for name in stack_services(docker, stack).await? {
        let out = docker.services().logs(name).tail(lines.to_string()).run().await?;
        logs.push_str(&out.stdout);
        logs.push_str(&out.stderr);
    }
    Ok(logs)
}

/// Names of the running task containers on this node, of one service or the whole stack.
pub async fn stack_containers(
    docker: &DockerCli,
    stack: &str,
    service: Option<&str>,
) -> Result<Vec<String>, ExecError> {
    let (key, value) = match service {
        Some(service) => ("com.docker.swarm.service.name", format!("{stack}_{service}")),
        None => ("com.docker.stack.namespace", stack.to_string()),
    };
    let out = docker
        .containers()
        .ps()
        .filter(ContainerFilter::Label(key.into(), value))
        .format("{{.Names}}")
        .run()
        .await?;
    Ok(out
        .stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// `docker service logs` of one Swarm service, which the manager gathers from every node. Lines are
/// prefixed `service.slot.taskid |`, which [`replica_lines`] reads.
pub async fn service_logs(docker: &DockerCli, service: &str, lines: usize) -> Result<String, ExecError> {
    let out = docker
        .services()
        .logs(service)
        .timestamps()
        .tail(lines.to_string())
        .run()
        .await?;
    Ok(out.stdout + &out.stderr)
}

/// The lines of one replica: `replica` is a slot number (`2`) or a task id (or its prefix).
pub fn replica_lines(logs: &str, replica: &str) -> String {
    let replica = replica.trim();
    if replica.is_empty() {
        return logs.to_owned();
    }
    let mut kept = String::new();
    for line in logs.lines() {
        let Some((prefix, _)) = line.split_once(" | ") else {
            continue;
        };
        // `openoxide-svc-3_app.2.abcdef |`
        let mut parts = prefix.trim().rsplitn(3, '.');
        let (task, slot) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        if slot == replica || (!task.is_empty() && task.starts_with(replica)) {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    kept
}
