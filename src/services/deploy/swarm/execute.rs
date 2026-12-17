//! The Swarm sibling of `execute`: render the stack file, deploy it from the manager and wait for
//! the rolling update to converge. Nothing here runs for standalone services.

use std::collections::BTreeMap;

use os::OsCli;
use os::exec::{CommandExecutor, ExecError};
use os::file::FileMode;
use serde_json::Value;

use super::distribute::{self, Distribution};
use super::render::{Mount, RenderInput, render};
use super::rollout;
use super::settings::{Context, SwarmSettings};
use crate::jobs::deploy_log::DeployLog;
use crate::services::deploy::execute::{detect_runtime_in, ensure_dir, fetch_and_build, head_commit, pull_image};
use crate::services::deploy::plan::{ContainerPlan, DeployPlan, Released, SwarmPlan, SwarmRecord};
use crate::services::deploy::rollout::Swap;
use crate::services::deploy::source::RepositoryAuth;
use crate::services::server_executor::ServerExecutor;
use crate::services::swarm;

fn container_of(plan: &DeployPlan) -> Result<(&ContainerPlan, &SwarmPlan), String> {
    plan.container()
        .and_then(|container| container.swarm.as_ref().map(|swarm| (container, swarm)))
        .ok_or_else(|| "This deployment is not planned for Swarm.".to_string())
}

fn errors(errors: Vec<super::settings::SettingsError>) -> String {
    let lines: Vec<String> = errors.iter().map(ToString::to_string).collect();
    format!("The Swarm settings are not valid: {}", lines.join("; "))
}

async fn write_stack_file(cli: &OsCli<'_>, path: &str, yaml: &str) -> Result<(), String> {
    if let Some((dir, _)) = path.rsplit_once('/') {
        ensure_dir(cli, dir).await?;
    }
    cli.file_api()
        .file(path)
        .write_stdin()
        .mode(FileMode::OwnerReadWrite)
        .execute(yaml.to_owned())
        .await
        .map_err(|e| format!("writing the stack file failed: {e}"))?;
    Ok(())
}

async fn create_configs(docker: &os::docker::DockerCli, swarm: &SwarmPlan, log: &mut DeployLog) -> Result<(), String> {
    for (name, content) in &swarm.configs {
        match docker
            .configs()
            .create(name)
            .label("openoxide.service_id", swarm.stack.trim_start_matches("openoxide-svc-"))
            .from_string(content)
            .run()
            .await
        {
            Ok(_) => log.step(format!("Created Docker config {name}")).await,
            // Names carry a hash of the content, so an existing one already holds these bytes.
            Err(ExecError::CommandFailed { stderr, .. }) if stderr.contains("already exists") => {}
            Err(error) => return Err(format!("docker config create failed: {error}")),
        }
    }
    Ok(())
}

/// The image the tasks run: `repo:tag@sha256:...` as the manager resolved it.
fn running_image(inspect: &Value) -> Option<String> {
    inspect
        .pointer("/Spec/TaskTemplate/ContainerSpec/Image")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn digest_of(image: &str) -> Option<String> {
    image.split_once('@').map(|(_, digest)| digest.to_owned())
}

/// The environment with its values hidden, for the snapshot kept with the deployment.
fn redacted(input: &RenderInput, settings: &SwarmSettings) -> Option<String> {
    let mut hidden = input.clone();
    hidden.environment = input
        .environment
        .keys()
        .map(|key| (key.clone(), "<redacted>".to_owned()))
        .collect::<BTreeMap<_, _>>();
    render(&hidden, settings).ok().map(|rendered| rendered.yaml)
}

/// Deploys `plan` as a stack of one Swarm service and returns what was released.
pub(crate) async fn deploy(
    plan: &DeployPlan,
    executor: &CommandExecutor,
    auth: Option<&RepositoryAuth>,
    swap: &Swap,
    uploader: &ServerExecutor,
    log: &mut DeployLog,
) -> Result<Released, String> {
    let (container, swarm_plan) = container_of(plan)?;
    let cli = OsCli::new(executor);
    let docker = cli.docker();

    let mut status = swarm::status(&docker).await?;
    // Like Dokploy, a host outside any Swarm becomes a one-node manager rather than failing the deploy.
    if !status.active {
        swarm::init(&docker, None).await?;
        status = swarm::status(&docker).await?;
    }
    if !status.manager {
        return Err("Swarm deploy needs a Swarm manager; this server is not one.".into());
    }
    swarm::ensure_overlay_networks(&docker).await?;
    let node = swarm::node_hostname(&docker, status.node_id.as_deref()).await;

    let mut settings = swarm_plan.settings.clone();
    let mut image = container.image.clone();
    let mut digest = None;
    let built_here = matches!(plan, DeployPlan::App { .. });
    // Refused before anything is built: an image only this node has cannot serve several nodes.
    let distribution = distribute::decide(
        &settings,
        swarm_plan.replicas,
        built_here,
        swarm_plan.push_to.as_deref(),
    )?;
    match plan {
        DeployPlan::App { .. } => fetch_and_build(plan, &cli, executor, auth, uploader, log).await?,
        DeployPlan::Image { .. } => {
            // Pulled here too so a bad reference fails before the stack is touched.
            pull_image(&docker, &image, log).await;
        }
        DeployPlan::Database { data_dir, .. } => {
            log.step(format!("Preparing data directory {data_dir}")).await;
            ensure_dir(&cli, data_dir).await?;
        }
        _ => {}
    }

    match distribution {
        Distribution::Pulled => {}
        Distribution::Push { target } => {
            digest = Some(distribute::push(&docker, &image, &target, log).await?);
            image = target;
        }
        Distribution::PinToBuildNode => {
            let node_id = status
                .node_id
                .as_deref()
                .ok_or("The manager did not report its node id, so the image cannot be pinned to it.")?;
            log.step("No registry is set: pinning the service to this node, the only one with the image")
                .await;
            settings
                .placement
                .get_or_insert_with(Default::default)
                .constraints
                .push(format!("node.id == {node_id}"));
        }
    }

    let has_local_mounts = swarm_plan
        .mounts
        .iter()
        .any(|mount| !matches!(mount, Mount::Config { .. }));
    let input = RenderInput {
        service_id: container.service_id as i64,
        image: &image,
        image_digest: digest.as_deref(),
        replicas: swarm_plan.replicas,
        command: container.command.clone(),
        environment: container.env.clone(),
        secrets: Vec::new(),
        mounts: swarm_plan.mounts.clone(),
        first_deploy_node: node.as_deref().filter(|_| has_local_mounts),
        context: Context {
            is_database: swarm_plan.is_database,
            reserved_ports: Vec::new(),
        },
    };
    let rendered = render(&input, &settings).map_err(errors)?;
    for warning in &rendered.warnings {
        log.step(format!("Warning: {warning}")).await;
    }

    log.step(format!("Writing the stack file {}", swarm_plan.stack_file))
        .await;
    write_stack_file(&cli, &swarm_plan.stack_file, &rendered.yaml).await?;
    create_configs(&docker, swarm_plan, log).await?;

    let before = rollout::previous(&docker, &swarm_plan.service).await;
    swap.mark(if before.is_new() {
        Swap::SWARM_FIRST
    } else {
        Swap::SWARM_UPDATING
    });
    log.step(format!("Running docker stack deploy {}", swarm_plan.stack))
        .await;
    let out = docker
        .stacks()
        .deploy(&swarm_plan.stack)
        .compose_file(&swarm_plan.stack_file)
        .prune()
        .with_registry_auth()
        .run()
        .await
        .map_err(|e| format!("docker stack deploy failed: {e}"))?;
    log.output(&out.stdout);
    log.output(&out.stderr);

    let converged = rollout::wait(
        &docker,
        &swarm_plan.service,
        &settings,
        swarm_plan.replicas,
        before,
        log,
    )
    .await?;
    swap.mark(0);
    log.step(format!(
        "Swarm service {} converged ({})",
        swarm_plan.service, converged.state
    ))
    .await;

    let inspect = docker
        .services()
        .inspect_raw(&swarm_plan.service)
        .await
        .map_err(|e| format!("docker service inspect failed: {e}"))?;
    let running = running_image(&inspect);
    let image_digest = digest.clone().or_else(|| running.as_deref().and_then(digest_of));

    let mut released = Released {
        image_ref: Some(running.clone().unwrap_or_else(|| image.clone())),
        compose_snapshot: redacted(&input, &settings),
        swarm: Some(SwarmRecord {
            service_version: before.version,
            update_state: converged.state,
            image_digest,
            pinned_node: has_local_mounts.then(|| node.clone()).flatten(),
        }),
        ..Released::default()
    };
    if let DeployPlan::App { dir, source_dir, .. } = plan {
        released.commit_sha = head_commit(&cli, dir).await;
        released.runtime = detect_runtime_in(uploader, &cli, source_dir).await;
    }
    Ok(released)
}
