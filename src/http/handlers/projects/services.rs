use std::collections::HashSet;
use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::cache;
use laravel::db;
use laravel::http::StatusCode;
use laravel::http::{Json, Query};
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{Sometimes, invalid};
use os::exec::ExecError;

use crate::actions;
use crate::events::{AuditRecorded, DashboardInvalidated, DashboardScope};
use crate::http::dto::deployments::ClearDeploymentsQuery;
use crate::http::dto::errors::ApiError;
use crate::http::dto::git_providers::SshKeyOption;
use crate::http::dto::servers::OpenTerminalInput;
use crate::http::dto::services::{
    ContainerLogsQuery, ContainerLogsResponse, DeleteServiceQuery, DependencyDirection, InstallTemplate,
    RotateWebhookResponse, ServiceDependency, ServiceSecrets, ServiceView, StoreService, UpdateService,
};
use crate::http::handlers::{projects, servers};
use crate::jobs::deploy_service::{ComposePlan, compose_plan, compose_service_names, container_name};
use crate::models::{
    DeployMode, Deployment, DeploymentStatus, Destination, Environment, GitProvider, Project, ProjectPolicy, Registry,
    Schedule, Server, ServerPolicy, Service, ServiceBackup, ServiceBackupRun, ServiceDomain, ServiceKind, ServiceMount,
    ServicePolicy, ServicePort, ServiceRedirect, ServiceSecurity, ServiceStatus, SshKey, User, Workspace,
};
use crate::services::deploy::{
    LOG_DRIVERS, RESTART_POLICIES, compose_error, compose_includes, memory_limit, parse_labels, parse_networks,
    replica_lines, restart_stack, service_logs, sqld_error, stack_containers, stack_logs, stack_services,
};
use crate::services::log_files;
use crate::services::public_ip;
use crate::services::server_executor::ServerExecutor;
use crate::services::swarm;
use crate::services::templates::{self, ResolveOptions, TemplateDefaults};
use crate::services::terminal;
use crate::services::topology;
use crate::services::vault;
use os::docker::DockerCli;
use os::docker::query::filter::ContainerFilter;

const CONTAINER_TIMEOUT: Duration = Duration::from_secs(60);

/// Authorizes, then resolves the executor for the service's server. Never the panel host itself.
pub(super) async fn load_authorized_service(
    user: &User,
    service_id: u64,
    ability: fn(&User, &Service) -> bool,
) -> laravel::Result<(Service, ServerExecutor)> {
    let service = Service::query()
        .with((Service::project, Service::server))
        .find_or_fail(service_id)
        .await?;
    user.authorize(ability, &service).await?;

    let server = service
        .server
        .try_loaded()
        .and_then(|server| server.as_ref())
        .ok_or_else(|| host_unavailable("Service has no server assigned."))?;
    // Swarm services are operated from a manager, which may not be the server the service names.
    let control;
    let server = if service.on_swarm() {
        control = server
            .control_server()
            .await
            .map_err(|error| host_unavailable(&error))?;
        &control
    } else {
        server
    };
    let executor = ServerExecutor::new(server).map_err(|error| host_unavailable(&error))?;

    Ok((service, executor))
}

fn host_unavailable(message: &str) -> laravel::Error {
    ApiError::response(StatusCode::CONFLICT, "host_unavailable", message)
}

fn remote_failed(action: &str, error: ExecError) -> laravel::Error {
    ApiError::response(
        StatusCode::BAD_GATEWAY,
        "remote_failed",
        format!("docker {action} failed: {error}"),
    )
}

#[derive(Clone, Copy)]
pub(super) enum ContainerOperation {
    Stop,
    Restart,
}

impl ContainerOperation {
    /// A compose stack is addressed as its project; everything else is one named container.
    async fn run(self, executor: &ServerExecutor, service: &Service) -> laravel::Result<()> {
        let docker = executor.docker(CONTAINER_TIMEOUT);
        let action = match self {
            Self::Stop => "stop",
            Self::Restart => "restart",
        };
        if service.on_swarm() && service.kind != ServiceKind::Compose {
            let stack = crate::services::deploy::swarm::stack_name(service.id as i64);
            // Like a STACK service, a Swarm one stops by removing its stack; a deploy brings it back.
            return match self {
                Self::Stop => docker.stacks().remove(&stack).run().await.map(drop),
                Self::Restart => restart_stack(&docker, &stack).await,
            }
            .map_err(|error| remote_failed(action, error));
        }
        let result = if service.kind == ServiceKind::Compose {
            let stack = stack(service)?;
            // Swarm has no stop: removing the stack is how it stops, and a deploy brings it back.
            if stack.stack {
                return match self {
                    Self::Stop => docker.stacks().remove(&stack.project).run().await.map(drop),
                    Self::Restart => restart_stack(&docker, &stack.project).await,
                }
                .map_err(|error| remote_failed(action, error));
            }
            let compose = docker.compose();
            match self {
                Self::Stop => {
                    let stop = compose.stop().project(stack.project);
                    stop.file(stack.file).env_file(stack.env_path).run().await
                }
                Self::Restart => {
                    let restart = compose.restart(Vec::<String>::new()).project(stack.project);
                    restart.file(stack.file).env_file(stack.env_path).run().await
                }
            }
        } else {
            let container = docker.container(container_name(service.id));
            match self {
                Self::Stop => container.stop().run().await,
                Self::Restart => container.restart().run().await,
            }
        };
        result.map(drop).map_err(|error| remote_failed(action, error))
    }
}

fn stack(service: &Service) -> laravel::Result<ComposePlan> {
    compose_plan(service, "").map_err(|error| ApiError::response(StatusCode::CONFLICT, "invalid_compose_source", error))
}

/// Stops or restarts the container while holding the service's operation lock, so a deployment
/// cannot start underneath it.
pub(super) async fn operate_container(
    service: &mut Service,
    executor: &ServerExecutor,
    operation: ContainerOperation,
    status: ServiceStatus,
) -> laravel::Result<()> {
    let busy = || {
        ApiError::response(
            StatusCode::CONFLICT,
            "deployment_in_progress",
            "Another operation on this service is in progress.",
        )
    };

    cache::lock(&actions::deployments::operation_lock(service.id), 2.minutes())?
        .get(async || {
            let deploying = Deployment::query()
                .filter(Deployment::service_id.eq(service.id) & Deployment::status.is_in(DeploymentStatus::ACTIVE))
                .exists()
                .await?;
            if deploying {
                return Err(busy());
            }
            operation.run(executor, service).await?;
            update!(service { status: status }).await?;
            Ok(())
        })
        .await?
        .ok_or_else(busy)
}

async fn authorized_server(user: &User, server_id: Option<u64>) -> laravel::Result<Option<Server>> {
    let Some(id) = server_id else {
        return Ok(None);
    };
    let server = Server::query().find_or_fail(id).await?;
    user.authorize(ServerPolicy::view, &server).await?;

    Ok(Some(server))
}

/// New services land on Swarm when their server manages one, as `docker swarm init` on the host
/// implies. The cached state is refreshed first because the periodic sync skips servers that never
/// opted in. Compose keeps its own stack flow, and libSQL stays standalone as in Dokploy.
async fn default_deploy_mode(server: Option<Server>, kind: ServiceKind, libsql: bool) -> DeployMode {
    let Some(mut server) = server.filter(|_| kind != ServiceKind::Compose && !libsql) else {
        return DeployMode::Standalone;
    };
    let fresh = server
        .swarm_checked_at
        .is_some_and(|at| laravel::now().timestamp().as_second() - at.as_second() < 60);
    if !server.swarm_manager() && !fresh {
        let refresh = swarm::sync(&mut server);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), refresh).await;
    }

    if server.swarm_manager() {
        DeployMode::Swarm
    } else {
        DeployMode::Standalone
    }
}

/// The environment must be in the service's project; the integrations must be the user's own.
async fn ensure_references_owned(
    user: &User,
    project_id: u64,
    environment_id: Option<u64>,
    git_provider_id: Option<u64>,
    ssh_key_id: Option<u64>,
    registry_id: Option<u64>,
) -> laravel::Result<()> {
    let scope = Workspace::active(user).await?.scope();
    if let Some(id) = environment_id
        && !Environment::query()
            .filter(Environment::id.eq(id) & Environment::project_id.eq(project_id))
            .exists()
            .await?
    {
        invalid!(environment_id => "Selected environment was not found.");
    }
    if let Some(id) = git_provider_id
        && !GitProvider::query()
            .filter(GitProvider::id.eq(id) & crate::in_workspace!(GitProvider, scope))
            .exists()
            .await?
    {
        invalid!(git_provider_id => "Selected Git provider was not found.");
    }
    if let Some(id) = ssh_key_id
        && !SshKey::query()
            .filter(SshKey::id.eq(id) & crate::in_workspace!(SshKey, scope) & SshKey::is_local.is_null())
            .exists()
            .await?
    {
        invalid!(ssh_key_id => "Selected SSH key was not found.");
    }
    if let Some(id) = registry_id
        && !Registry::query()
            .filter(Registry::id.eq(id) & crate::in_workspace!(Registry, scope))
            .exists()
            .await?
    {
        invalid!(registry_id => "Selected registry was not found.");
    }

    Ok(())
}

pub async fn show(Authenticated(user): Authenticated<User>, service: Service) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let service = Service::query()
        .with((Service::project, Service::server))
        .find_or_fail(service.id)
        .await?;
    user.authorize(ServicePolicy::view, &service).await?;

    let project = service
        .project
        .try_loaded()
        .cloned()
        .ok_or_else(|| laravel::Error::msg("Service project not found"))?;

    let (
        environments,
        servers,
        git_providers,
        ssh_keys,
        registries,
        destinations,
        domains,
        ports,
        mounts,
        redirects,
        securities,
        backups,
        deployments,
        schedules,
    ) = tokio::try_join!(
        project.environments().order_by(Environment::id.asc()).get(),
        Server::query()
            .filter(crate::in_workspace!(Server, scope))
            .order_by(Server::id.desc())
            .get(),
        GitProvider::query()
            .filter(crate::in_workspace!(GitProvider, scope))
            .order_by(GitProvider::name.asc())
            .get(),
        SshKey::query()
            .filter(crate::in_workspace!(SshKey, scope) & SshKey::is_local.is_null())
            .order_by(SshKey::name.asc())
            .get(),
        Registry::query()
            .filter(crate::in_workspace!(Registry, scope))
            .order_by(Registry::name.asc())
            .get(),
        Destination::query()
            .filter(crate::in_workspace!(Destination, scope))
            .order_by(Destination::name.asc())
            .get(),
        ServiceDomain::query()
            .filter(ServiceDomain::service_id.eq(service.id))
            .order_by(ServiceDomain::id.desc())
            .get(),
        ServicePort::query()
            .filter(ServicePort::service_id.eq(service.id))
            .order_by(ServicePort::id.desc())
            .get(),
        ServiceMount::query()
            .filter(ServiceMount::service_id.eq(service.id))
            .order_by(ServiceMount::id.desc())
            .get(),
        ServiceRedirect::query()
            .filter(ServiceRedirect::service_id.eq(service.id))
            .order_by(ServiceRedirect::id.desc())
            .get(),
        ServiceSecurity::query()
            .filter(ServiceSecurity::service_id.eq(service.id))
            .order_by(ServiceSecurity::id.desc())
            .get(),
        ServiceBackup::query()
            .filter(ServiceBackup::service_id.eq(service.id))
            .order_by(ServiceBackup::id.desc())
            .get(),
        Deployment::query()
            .filter(Deployment::service_id.eq(service.id))
            .order_by(Deployment::id.desc())
            .limit(30)
            .get(),
        Schedule::query()
            .filter(Schedule::service_id.eq(service.id))
            .order_by(Schedule::id.desc())
            .get(),
    )?;

    let backup_runs = ServiceBackupRun::query()
        .filter(ServiceBackupRun::service_backup_id.is_in(backups.iter().map(|backup| backup.id).collect::<Vec<_>>()))
        .order_by(ServiceBackupRun::id.desc())
        .limit(100)
        .get()
        .await?;

    let dependencies = service_dependencies(&service, &project, &environments, &servers).await?;
    let service_view = ServiceView::from(service);
    let servers = servers
        .into_iter()
        .map(|server| {
            let mut value = serde_json::to_value(&server).unwrap_or_default();
            value["public_ip"] = serde_json::json!(public_ip::server_public_ip(&server));
            value
        })
        .collect::<Vec<_>>();

    Ok(inertia::render(
        "ServiceShow",
        props! {
            project => project,
            service => service_view,
            environments => environments,
            servers => servers,
            gitProviders => git_providers.into_iter().map(crate::http::handlers::git_providers::to_view).collect::<Vec<_>>(),
            sshKeys => ssh_keys.into_iter().map(|key| SshKeyOption {
                key_type: key.public_key.split_whitespace().next().map(str::to_string),
                id: key.id,
                name: key.name,
                fingerprint: key.fingerprint,
            }).collect::<Vec<_>>(),
            registries => registries,
            destinations => destinations,
            domains => domains,
            ports => ports,
            mounts => mounts,
            redirects => redirects,
            securities => securities,
            backups => backups,
            backupRuns => backup_runs_with_output(backup_runs).await,
            deployments => crate::http::handlers::deployments::with_logs(deployments).await,
            schedules => schedules,
            dependencies => dependencies,
        },
    ))
}

/// What this service calls and what calls it, from the project's environment variables.
async fn service_dependencies(
    service: &Service,
    project: &Project,
    environments: &[Environment],
    servers: &[Server],
) -> laravel::Result<Vec<ServiceDependency>> {
    let siblings = project.services().get().await?;
    let edges = topology::project_edges(&siblings, servers, environments).await?;
    let server_name = |id: Option<u64>| {
        id.and_then(|id| servers.iter().find(|server| server.id == id))
            .map(|server| server.name.clone())
    };
    Ok(edges
        .into_iter()
        .filter_map(|edge| {
            let (direction, other_id, server_id) = if edge.source_service_id == service.id {
                (
                    DependencyDirection::Outgoing,
                    edge.target_service_id,
                    edge.target_server_id,
                )
            } else if edge.target_service_id == service.id {
                (
                    DependencyDirection::Incoming,
                    edge.source_service_id,
                    edge.source_server_id,
                )
            } else {
                return None;
            };
            let other = siblings.iter().find(|candidate| candidate.id == other_id)?;
            Some(ServiceDependency {
                direction,
                kind: edge.kind,
                env_key: edge.env_key,
                protocol: edge.protocol,
                port: edge.port,
                service_id: other.id,
                name: other.name.clone(),
                status: other.status,
                service_kind: other.kind,
                db_kind: other.db_kind.clone(),
                image: other.image.clone(),
                repo_url: other.repo_url.clone(),
                template_id: other.template_id.clone(),
                template_logo: other.template_logo.clone(),
                runtime: other.runtime.clone(),
                compose_yaml: other.compose_yaml.clone(),
                compose_type: other.compose_type.clone(),
                source_type: other.source_type.clone(),
                container_id: other.container_id.clone(),
                server_id,
                server_name: server_name(server_id),
            })
        })
        .collect())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    project: Project,
    Valid(form): Valid<StoreService>,
) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::update, &project).await?;

    let server = authorized_server(&user, form.server_id).await?;
    let server_id = server.as_ref().map(|server| server.id);
    let deploy_mode = default_deploy_mode(
        server,
        form.kind,
        is_libsql(form.db_kind.as_deref(), form.image.as_deref()),
    )
    .await;
    ensure_references_owned(
        &user,
        project.id,
        form.environment_id,
        form.git_provider_id,
        form.ssh_key_id,
        form.registry_id,
    )
    .await?;

    if let Err(error) = memory_limit(form.memory_limit.as_deref()) {
        invalid!(memory_limit => error);
    }
    if let Some(error) = form.compose_yaml.as_deref().and_then(compose_error) {
        invalid!(compose_yaml => error);
    }
    let sqld_node = form.sqld_node.as_deref().unwrap_or("primary");
    if form.kind == ServiceKind::Database && is_libsql(form.db_kind.as_deref(), form.image.as_deref()) {
        check_sqld(sqld_node, form.sqld_primary_url.as_deref())?;
    }
    if let Some(env_vars) = form.env_vars.as_deref()
        && let Err(error) = vault::check_references(user.id, env_vars).await
    {
        invalid!(env_vars => error);
    }

    let branch = form.branch.as_deref().unwrap_or("main");
    let build_type = form
        .build_type
        .as_deref()
        .or((form.kind == ServiceKind::App).then_some("RAILPACK"));
    let compose_type = form
        .compose_type
        .as_deref()
        .or((form.kind == ServiceKind::Compose).then_some("DOCKER-COMPOSE"));

    let service = create!(Service {
        project_id: project.id,
        environment_id: form.environment_id,
        server_id: server_id,
        deploy_mode: deploy_mode,
        name: &form.name,
        description: form.description.as_deref(),
        kind: form.kind,
        image: form.image.as_deref(),
        repo_url: form.repo_url.as_deref(),
        branch: branch,
        dockerfile_path: form.dockerfile_path.as_deref(),
        build_type: build_type,
        runtime: form.runtime.as_deref(),
        compose_yaml: form.compose_yaml.as_deref(),
        compose_type: compose_type,
        cpu_limit: form.cpu_limit.as_deref(),
        memory_limit: form.memory_limit.as_deref(),
        db_kind: form.db_kind.as_deref(),
        db_name: form.db_name.as_deref(),
        db_user: form.db_user.as_deref(),
        db_password_encrypted: form.db_password.as_deref(),
        git_provider_id: form.git_provider_id,
        ssh_key_id: form.ssh_key_id,
        registry_id: form.registry_id,
        install_command: form.install_command.as_deref(),
        build_command: form.build_command.as_deref(),
        start_command: form.start_command.as_deref(),
        auto_deploy: form.auto_deploy,
        port: form.port,
        domain: form.domain.as_deref(),
        env_vars_encrypted: form.env_vars.as_deref(),
        sqld_node: sqld_node,
        sqld_primary_url: form.sqld_primary_url.as_deref().filter(|url| !url.trim().is_empty()),
        enable_namespaces: form.enable_namespaces,
        status: ServiceStatus::Idle,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.created",
        "deployments",
        "service",
        Some(&form.name),
        None,
    )
    .await;

    // Apps and compose stacks are created empty and configured on the service page.
    let redirect = match service.kind {
        ServiceKind::App | ServiceKind::Compose => redirect!(show, &service),
        ServiceKind::Database => redirect!(projects::show, &project),
    };

    Ok(redirect.with("status", "Service created."))
}

pub async fn install_template(
    Authenticated(user): Authenticated<User>,
    project: Project,
    Valid(form): Valid<InstallTemplate>,
) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::update, &project).await?;

    let server = authorized_server(&user, form.server_id).await?;
    let server_id = server.as_ref().map(|server| server.id);
    let server_ip = server
        .as_ref()
        .and_then(public_ip::server_public_ip)
        .map(|ip| ip.to_string());
    ensure_references_owned(&user, project.id, form.environment_id, None, None, None).await?;

    let (compose_yaml, template_toml) = match form.compose_yaml {
        Some(yaml) => (yaml, form.template_toml.unwrap_or_default()),
        _ => {
            let files = templates::fetch_template_files(&form.template_id)
                .await
                .map_err(|error| {
                    ApiError::response(StatusCode::BAD_GATEWAY, "template_fetch_failed", error.to_string())
                })?;
            let toml = form.template_toml.unwrap_or(files.toml);
            (files.compose, toml)
        }
    };

    if let Some(error) = compose_error(&compose_yaml) {
        invalid!(compose_yaml => error);
    }

    let environment_name = match form.environment_id {
        Some(id) => Environment::query().find(id).await?.map(|environment| environment.name),
        None => None,
    };
    let options = ResolveOptions {
        server_ip: server_ip.as_deref(),
        project_name: Some(project.name.as_str()),
        environment: environment_name.as_deref(),
        overrides: form.variables,
    };
    let TemplateDefaults {
        env_vars,
        domain,
        port,
        domains,
        mounts,
    } = templates::defaults(&template_toml, &options);

    let declared = compose_service_names(&compose_yaml);
    if !compose_includes(&compose_yaml)
        && let Some(domain) = domains.iter().find(|domain| !declared.contains(&domain.service_name))
    {
        invalid!(template_toml => format!(
            "A domain points to `{}`, which the compose file does not declare.",
            domain.service_name
        ));
    }
    let mut targets = HashSet::new();
    for mount in &mounts {
        // `./a`, `a` and `.//a` are the same file.
        let target: Vec<&str> = mount
            .file_path
            .split('/')
            .filter(|segment| !segment.is_empty() && *segment != ".")
            .collect();
        if !targets.insert(target) {
            invalid!(template_toml => format!("The template mounts `{}` more than once.", mount.file_path));
        }
    }

    let service = db::transaction(async |_| {
        let service = create!(Service {
            project_id: project.id,
            environment_id: form.environment_id,
            server_id: server_id,
            name: &form.name,
            description: form.description.as_deref(),
            kind: ServiceKind::Compose,
            branch: "main",
            compose_yaml: Some(compose_yaml.as_str()),
            compose_type: Some("DOCKER-COMPOSE"),
            template_id: Some(form.template_id.as_str()),
            template_logo: form.template_logo.as_deref(),
            auto_deploy: false,
            port: port,
            domain: domain.as_deref(),
            env_vars_encrypted: env_vars.as_deref(),
            status: ServiceStatus::Idle,
        })
        .await?;

        for template_domain in &domains {
            create!(ServiceDomain {
                service_id: service.id,
                host: template_domain.host.as_str(),
                path: template_domain.path.as_deref().unwrap_or("/"),
                port: i32::try_from(template_domain.port).unwrap_or(port).clamp(1, 65535),
                https: template_domain.https,
                certificate_type: template_domain.certificate_type,
                strip_path: template_domain.strip_path,
                internal_path: template_domain.internal_path.as_deref(),
                service_name: Some(template_domain.service_name.as_str()),
            })
            .await?;
        }

        for mount in &mounts {
            let name = mount.file_path.trim_start_matches("./");
            create!(ServiceMount {
                service_id: service.id,
                mount_type: "file",
                source: name,
                target: name,
                content: Some(mount.content.as_str()),
                read_only: true,
            })
            .await?;
        }

        Ok(service)
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.created",
        "deployments",
        "service",
        Some(&form.name),
        None,
    )
    .await;

    if form.deploy {
        let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
        let deployment = actions::deployments::start(&user, &service, None).await?;
        return Ok(redirect!(projects::show, &project).with(
            "status",
            format!("Service created from template. Deployment #{} queued.", deployment.id),
        ));
    }

    Ok(redirect!(projects::show, &project).with("status", "Service created from template."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(mut form): Valid<UpdateService>,
) -> laravel::Result<Redirect> {
    let mut service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;

    authorized_server(&user, form.server_id.present().copied().flatten()).await?;
    ensure_references_owned(
        &user,
        service.project_id,
        form.environment_id.present().copied().flatten(),
        form.git_provider_id.present().copied().flatten(),
        form.ssh_key_id.present().copied().flatten(),
        form.registry_id.present().copied().flatten(),
    )
    .await?;

    if let Sometimes::Present(replicas) = &mut form.replicas {
        let ceiling = if service.on_swarm() || form.deploy_mode.present() == Some(&DeployMode::Swarm) {
            1000
        } else {
            10
        };
        *replicas = (*replicas).clamp(1, ceiling);
    }
    for value in [
        &mut form.healthcheck_interval,
        &mut form.healthcheck_timeout,
        &mut form.healthcheck_retries,
    ] {
        if let Sometimes::Present(value) = value {
            *value = (*value).max(1);
        }
    }
    validate_runtime(&form)?;
    validate_deploy_mode(&service, &form).await?;
    if let Some(env_vars) = form.env_vars.present().and_then(|value| value.as_deref())
        && let Err(error) = vault::check_references(user.id, env_vars).await
    {
        invalid!(env_vars => error);
    }
    validate_definition(&service, &form)?;
    validate_sqld(&service, &form)?;
    if form.clear_external_port == Some(true) {
        form.external_port = Sometimes::Present(None);
    }

    let branch = match form.branch.present() {
        Some(branch) => branch.clone().unwrap_or_else(|| "main".to_string()),
        None => service.branch.clone(),
    };

    update!(service {
        branch: branch,
        ..&form
    })
    .await?;

    if let Some(password) = form.db_password.as_deref() {
        update!(service {
            db_password_encrypted: Some(password),
        })
        .await?;
    }

    AuditRecorded::emit(
        &user,
        "service.updated",
        "deployments",
        "service",
        Some(&service.name),
        None,
    )
    .await;

    Ok(redirect!(show, &service).with("status", "Service updated."))
}

/// Switching to Swarm needs a server in a Swarm whose manager the panel can reach; the choice is
/// refused here rather than at the first deploy.
async fn validate_deploy_mode(service: &Service, form: &UpdateService) -> laravel::Result<()> {
    let Some(mode) = form.deploy_mode.present().copied() else {
        return Ok(());
    };
    if mode != DeployMode::Swarm || service.on_swarm() {
        return Ok(());
    }
    if service.kind == ServiceKind::Compose {
        invalid!(deploy_mode => "Compose services reach Swarm through the STACK type.");
    }
    let server_id = match form.server_id.present() {
        Some(server_id) => *server_id,
        None => service.server_id,
    };
    let Some(server_id) = server_id else {
        invalid!(deploy_mode => "Pick a server before choosing Swarm.");
    };
    let server = Server::find_or_fail(server_id).await?;
    let manager = server.swarm_manager() || server.swarm_manager_server_id.is_some();
    if !manager {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "swarm_unavailable",
            format!(
                "{} is not in a Swarm. Initialise or join one from Infrastructure first.",
                server.name
            ),
        ));
    }
    if let Err(error) = server.control_server().await {
        return Err(ApiError::response(StatusCode::CONFLICT, "swarm_unavailable", error));
    }
    Ok(())
}

/// Only what the request changes, so an old bad value does not block unrelated saves.
fn validate_definition(service: &Service, form: &UpdateService) -> laravel::Result<()> {
    let changed = |sent: &Sometimes<Option<String>>, stored: &Option<String>| {
        sent.present()
            .cloned()
            .flatten()
            .filter(|value| Some(value) != stored.as_ref())
    };
    if let Err(error) = memory_limit(changed(&form.memory_limit, &service.memory_limit).as_deref()) {
        invalid!(memory_limit => error);
    }
    if let Err(error) = memory_limit(changed(&form.memory_reservation, &service.memory_reservation).as_deref()) {
        invalid!(memory_reservation => error);
    }
    if let Some(error) = changed(&form.compose_yaml, &service.compose_yaml)
        .as_deref()
        .and_then(compose_error)
    {
        invalid!(compose_yaml => error);
    }
    Ok(())
}

/// A replica needs its primary and nothing else follows one, judged on the values after the save.
fn validate_sqld(service: &Service, form: &UpdateService) -> laravel::Result<()> {
    let kind = match form.db_kind.present() {
        Some(kind) => kind.as_deref(),
        None => service.db_kind.as_deref(),
    };
    let image = match form.image.present() {
        Some(image) => image.as_deref(),
        None => service.image.as_deref(),
    };
    if service.kind != ServiceKind::Database || !is_libsql(kind, image) {
        return Ok(());
    }
    let node = form.sqld_node.present().unwrap_or(&service.sqld_node);
    let primary_url = match form.sqld_primary_url.present() {
        Some(url) => url.as_deref(),
        None => service.sqld_primary_url.as_deref(),
    };
    check_sqld(node, primary_url)
}

fn check_sqld(node: &str, primary_url: Option<&str>) -> laravel::Result<()> {
    match sqld_error(node, primary_url) {
        Some(("sqld_node", error)) => invalid!(sqld_node => error),
        Some((_, error)) => invalid!(sqld_primary_url => error),
        None => Ok(()),
    }
}

fn is_libsql(db_kind: Option<&str>, image: Option<&str>) -> bool {
    db_kind
        .filter(|kind| !kind.is_empty())
        .or(image)
        .is_some_and(|kind| kind.to_ascii_lowercase().contains("libsql"))
}

/// Refused here rather than at the next deploy.
fn validate_runtime(form: &UpdateService) -> laravel::Result<()> {
    let text = |value: &Sometimes<Option<String>>| value.present().cloned().flatten().unwrap_or_default();
    let policy = text(&form.restart_policy);
    if !policy.is_empty() && !RESTART_POLICIES.contains(&policy.as_str()) {
        invalid!(restart_policy => "Unknown restart policy.");
    }
    let driver = text(&form.log_driver);
    if !driver.is_empty() && !LOG_DRIVERS.contains(&driver.as_str()) {
        invalid!(log_driver => "Unknown log driver.");
    }
    if let Some(Some(seconds)) = form.stop_grace_period.present()
        && !(0..=3600).contains(seconds)
    {
        invalid!(stop_grace_period => "Stop grace period must be between 0 and 3600 seconds.");
    }
    if let Err(error) = parse_labels(&text(&form.container_labels)) {
        invalid!(container_labels => error);
    }
    if let Err(error) = parse_networks(&text(&form.custom_networks)) {
        invalid!(custom_networks => error);
    }
    Ok(())
}

pub async fn stop(Authenticated(user): Authenticated<User>, service: Service) -> laravel::Result<Redirect> {
    let (mut service, executor) = load_authorized_service(&user, service.id, ServicePolicy::update).await?;
    operate_container(
        &mut service,
        &executor,
        ContainerOperation::Stop,
        ServiceStatus::Stopped,
    )
    .await?;

    AuditRecorded::emit(
        &user,
        "service.stopped",
        "deployments",
        "service",
        Some(&service.name),
        None,
    )
    .await;

    Ok(redirect!(show, &service).with("status", "Service stopped."))
}

pub async fn restart(Authenticated(user): Authenticated<User>, service: Service) -> laravel::Result<Redirect> {
    let (mut service, executor) = load_authorized_service(&user, service.id, ServicePolicy::update).await?;
    operate_container(
        &mut service,
        &executor,
        ContainerOperation::Restart,
        ServiceStatus::Running,
    )
    .await?;

    AuditRecorded::emit(
        &user,
        "service.restarted",
        "deployments",
        "service",
        Some(&service.name),
        None,
    )
    .await;

    Ok(Redirect::back().with("status", "Service restarted."))
}

pub async fn rotate_webhook(
    Authenticated(user): Authenticated<User>,
    service: Service,
) -> laravel::Result<Json<RotateWebhookResponse>> {
    let mut service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;

    let token = format!("whk_{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
    update!(service {
        webhook_token_encrypted: Some(token.as_str()),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "service.webhook_rotated",
        "deployments",
        "service",
        Some(&service.name),
        None,
    )
    .await;

    Ok(Json(RotateWebhookResponse { token }))
}

/// Decrypted env vars and database password, fetched only when the user opens or reveals them.
pub async fn secrets(
    Authenticated(user): Authenticated<User>,
    service: Service,
) -> laravel::Result<Json<ServiceSecrets>> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;

    Ok(Json(ServiceSecrets {
        env_vars: service
            .env_vars_encrypted
            .as_ref()
            .map(|value| value.to_string())
            .unwrap_or_default(),
        db_password: service
            .db_password_encrypted
            .as_ref()
            .map(|value| value.to_string())
            .unwrap_or_default(),
    }))
}

pub async fn clear_deployments(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Query(query): Query<ClearDeploymentsQuery>,
) -> laravel::Result<Redirect> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;

    let active = Deployment::query()
        .filter(Deployment::service_id.eq(service.id) & Deployment::status.is_in(DeploymentStatus::ACTIVE))
        .get()
        .await?;
    let force = query.force.unwrap_or(false);
    let mut history = Deployment::query().filter(Deployment::service_id.eq(service.id));
    if force {
        for deployment in &active {
            actions::deployments::cancel(&user, &service, deployment.id).await?;
        }
    } else {
        history = history.filter(!Deployment::status.is_in(DeploymentStatus::ACTIVE));
    }
    let deleted = history.delete().await?;
    let skipped = if force { 0 } else { active.len() };

    DashboardInvalidated::new(user.id, DashboardScope::Deployments, None)
        .for_project(service.project_id)
        .for_service(service.id)
        .after_commit()
        .await;

    AuditRecorded::emit(
        &user,
        "service.deployments_cleared",
        "deployments",
        "service",
        Some(&service.name),
        Some(&format!("{deleted} deleted, {skipped} active kept")),
    )
    .await;

    let status = match skipped {
        0 => format!("Deployment history cleared ({deleted} deleted)."),
        _ => format!("Deployment history cleared ({deleted} deleted, {skipped} active kept)."),
    };
    Ok(redirect!(show, &service).with("status", status))
}

/// The output of one member of a compose stack, looked up among the stack's own so a request cannot
/// name any other container on the host.
async fn member_logs(docker: &DockerCli, stack: &ComposePlan, member: &str) -> laravel::Result<String> {
    let failed = |error| remote_failed("logs", error);
    let gone = || {
        ApiError::response(
            StatusCode::NOT_FOUND,
            "container_not_found",
            "That container is no longer part of this stack.",
        )
    };

    if stack.stack {
        let name = format!("{}_{member}", stack.project);
        if !stack_services(docker, &stack.project)
            .await
            .map_err(failed)?
            .contains(&name)
        {
            return Err(gone());
        }
        let out = docker.services().logs(name).tail("200").run().await.map_err(failed)?;
        return Ok(out.stdout + &out.stderr);
    }

    let listed = docker
        .containers()
        .ps()
        .all()
        .filter(ContainerFilter::Label(
            "com.docker.compose.project".into(),
            stack.project.clone(),
        ))
        .format("{{.Names}}")
        .run()
        .await
        .map_err(failed)?;
    if !listed.stdout.lines().any(|name| name.trim() == member) {
        return Err(gone());
    }
    docker.container(member).logs().tail(200).output().await.map_err(failed)
}

async fn backup_runs_with_output(runs: Vec<ServiceBackupRun>) -> Vec<serde_json::Value> {
    let mut values = Vec::with_capacity(runs.len());
    for run in &runs {
        values.push(log_files::embed(run, "output", run.log_path.as_deref()).await);
    }
    values
}

pub async fn logs(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Query(query): Query<ContainerLogsQuery>,
) -> laravel::Result<Json<ContainerLogsResponse>> {
    let (service, executor) = load_authorized_service(&user, service.id, ServicePolicy::view).await?;
    let docker = executor.docker(CONTAINER_TIMEOUT);
    if service.on_swarm() && service.kind != ServiceKind::Compose {
        let name = format!("{}_app", crate::services::deploy::swarm::stack_name(service.id as i64));
        let logs = service_logs(&docker, &name, 200)
            .await
            .map_err(|error| remote_failed("service logs", error))?;
        let logs = match query.replica.as_deref().filter(|replica| !replica.is_empty()) {
            Some(replica) => replica_lines(&logs, replica),
            None => logs,
        };
        return Ok(Json(ContainerLogsResponse { logs }));
    }
    // `output` joins stdout with stderr, where `docker logs` replays the container's own stderr.
    let logs = if service.kind == ServiceKind::Compose {
        let stack = stack(&service)?;
        if let Some(member) = &query.container {
            let logs = member_logs(&docker, &stack, member).await?;
            return Ok(Json(ContainerLogsResponse { logs }));
        }
        if stack.stack {
            stack_logs(&docker, &stack.project, 200).await
        } else {
            let compose = docker.compose();
            let logs = compose.logs_all().project(stack.project).file(stack.file);
            let logs = logs.env_file(stack.env_path).no_color().tail(200);
            logs.output().await.map(|out| out.stdout + &out.stderr)
        }
    } else {
        let container = docker.container(container_name(service.id));
        container.logs().tail(200).output().await
    }
    .map_err(|error| remote_failed("logs", error))?;

    Ok(Json(ContainerLogsResponse { logs }))
}

/// `target` is a compose service already checked against the stack's compose file.
async fn resolve_terminal_container(
    service: &Service,
    target: Option<&str>,
    executor: &ServerExecutor,
) -> laravel::Result<String> {
    let recorded = service.container_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(id) = recorded.filter(|_| target.is_none()) {
        if id.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(ApiError::response(
                StatusCode::BAD_REQUEST,
                "invalid_container",
                "Invalid container identifier.",
            ));
        }
        return Ok(id.to_string());
    }

    if service.kind == ServiceKind::Compose {
        let stack = stack(service)?;
        let docker = executor.docker(CONTAINER_TIMEOUT);
        if stack.stack {
            let containers = stack_containers(&docker, &stack.project, target)
                .await
                .map_err(|error| remote_failed("ps", error))?;
            return containers.into_iter().next().ok_or_else(|| {
                ApiError::response(
                    StatusCode::CONFLICT,
                    "container_not_running",
                    "No running task of this stack was found on the server.",
                )
            });
        }
        let compose = docker.compose();
        let mut ps = compose
            .ps()
            .project(stack.project)
            .file(stack.file)
            .env_file(stack.env_path)
            .quiet();
        if let Some(name) = target {
            ps = ps.service(name);
        }
        let output = ps.run().await.map_err(|error| remote_failed("compose ps", error))?;
        let first = output
            .stdout
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(str::to_string);
        return first.ok_or_else(|| {
            ApiError::response(
                StatusCode::CONFLICT,
                "container_not_running",
                match target {
                    Some(name) => format!("No running container found for compose service `{name}`."),
                    None => "No running container found for this compose service.".to_string(),
                },
            )
        });
    }

    Ok(container_name(service.id))
}

/// A stopped or missing container cannot take a shell; say so instead of failing inside the session setup.
async fn ensure_container_running(executor: &ServerExecutor, container: &str) -> laravel::Result<()> {
    let not_running = || {
        ApiError::response(
            StatusCode::CONFLICT,
            "container_not_running",
            "The container is not running. Deploy or restart the service to open a terminal.",
        )
    };
    match executor
        .docker(CONTAINER_TIMEOUT)
        .containers()
        .inspect_raw(container)
        .await
    {
        Ok(state) if state["State"]["Running"] == true => Ok(()),
        Ok(_) => Err(not_running()),
        Err(error) if error.to_string().contains("No such") => Err(not_running()),
        Err(error) => Err(ApiError::response(
            StatusCode::BAD_GATEWAY,
            "remote_failed",
            format!("docker inspect failed: {error}"),
        )),
    }
}

/// task -> node -> panel server, and the task's container name on that node.
async fn resolve_swarm_terminal(
    user: &User,
    service: &Service,
    server: &Server,
    task_id: Option<&str>,
) -> laravel::Result<(Server, String)> {
    use crate::services::deploy::swarm::{rollout::tasks, stack_name};
    let conflict = |code: &'static str, message: String| ApiError::response(StatusCode::CONFLICT, code, message);
    if let Some(id) = task_id
        && !id.chars().all(|c| c.is_ascii_alphanumeric())
    {
        invalid!(task_id => "Invalid task id.");
    }
    let control = server
        .control_server()
        .await
        .map_err(|error| host_unavailable(&error))?;
    let docker = crate::services::swarm::docker(&control).map_err(|error| host_unavailable(&error))?;
    let stack = stack_name(service.id as i64);
    let listed = tasks(&docker, &format!("{stack}_app"))
        .await
        .map_err(|error| ApiError::response(StatusCode::BAD_GATEWAY, "remote_failed", error))?;
    let task = listed
        .iter()
        .filter(|task| task.desired_state.eq_ignore_ascii_case("running") && task.current_state.starts_with("Running"))
        .find(|task| task_id.is_none_or(|id| task.id.starts_with(id)))
        .ok_or_else(|| {
            conflict(
                "container_not_running",
                "No running task of this service was found.".into(),
            )
        })?;

    let owner = Project::query().find_or_fail(service.project_id).await?.user_id;
    let node = crate::services::swarm::node_server(&docker, owner, &task.node)
        .await
        .map_err(|error| host_unavailable(&error))?
        .ok_or_else(|| {
            conflict(
                "node_not_registered",
                format!("Add node {} as a server to open a shell in its containers.", task.node),
            )
        })?;
    user.authorize(ServerPolicy::update, &node).await?;
    servers::authorized_key(user, &node).await?;

    let executor = ServerExecutor::new(&node).map_err(|error| host_unavailable(&error))?;
    let local = stack_containers(&executor.docker(CONTAINER_TIMEOUT), &stack, Some("app"))
        .await
        .map_err(|error| remote_failed("ps", error))?;
    let container = local
        .iter()
        .find(|name| name.ends_with(&task.id))
        .or_else(|| local.first())
        .cloned()
        .ok_or_else(|| {
            conflict(
                "container_not_running",
                format!("The task is not running on {} yet.", node.name),
            )
        })?;
    Ok((node, container))
}

pub async fn terminal_open(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<OpenTerminalInput>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let service = Service::query()
        .with((Service::project, Service::server))
        .find_or_fail(service.id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;

    let server = service
        .server
        .try_loaded()
        .and_then(|s| s.as_ref())
        .ok_or_else(|| host_unavailable("Service has no server assigned."))?;
    user.authorize(ServerPolicy::update, server).await?;

    servers::authorized_key(&user, server).await?;

    let target = form.service_name.as_deref().filter(|name| !name.is_empty());
    if let Some(name) = target {
        if service.kind != ServiceKind::Compose {
            invalid!(service_name => "Only compose stacks have services to choose from.");
        }
        let declared = compose_service_names(service.compose_yaml.as_deref().unwrap_or_default());
        if !declared.iter().any(|declared| declared == name) {
            invalid!(service_name => "This stack's compose file has no such service.");
        }
    }

    // A Swarm task lives on one node: the shell opens through that node's own server.
    let node_server;
    let (server, container) = if service.on_swarm() && service.kind != ServiceKind::Compose {
        let (node, container) = resolve_swarm_terminal(&user, &service, server, form.task_id.as_deref()).await?;
        node_server = node;
        (&node_server, container)
    } else {
        let executor = ServerExecutor::new(server).map_err(|error| host_unavailable(&error))?;
        let container = resolve_terminal_container(&service, target, &executor).await?;
        if service.kind != ServiceKind::Compose {
            ensure_container_running(&executor, &container).await?;
        }
        (server, container)
    };
    let cols = form.cols.unwrap_or(100);
    let rows = form.rows.unwrap_or(28);

    match terminal::open_container_session(server, &container, user.id, cols, rows, form.shell.as_deref()).await {
        Ok((ticket, ws_port)) => Ok((
            StatusCode::OK,
            Json(serde_json::json!({ "ticket": ticket, "ws_port": ws_port })),
        )),
        Err(err) => Err(ApiError::response(StatusCode::BAD_GATEWAY, "terminal_failed", err)),
    }
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Query(query): Query<DeleteServiceQuery>,
) -> laravel::Result<Redirect> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::delete, &service).await?;
    let project_id = service.project_id;
    let svc_name = service.name.clone();

    let warnings = match actions::services::delete(service, query.remove_volumes.unwrap_or(false)).await? {
        Ok(warnings) => warnings,
        Err(reason) => return Ok(Redirect::back().with("status", format!("Delete failed: {reason}"))),
    };

    AuditRecorded::emit(
        &user,
        "service.deleted",
        "deployments",
        "service",
        Some(&svc_name),
        None,
    )
    .await;

    let status = match warnings.first() {
        None => "Service deleted.".to_string(),
        Some(warning) => format!("Service deleted, but cleanup of its files failed: {warning}"),
    };
    Ok(redirect!(projects::show, project_id).with("status", status))
}
