use std::path::Path;
use std::time::Duration;

use os::OsCli;
use os::docker::DockerCli;
use os::docker::core::types::NodeRole;
use os::docker::core::{Mount, Port};
use os::docker::handles::RestartPolicy;
use os::docker::query::filter::{ContainerFilter, TaskDesiredState, TaskFilter};
use os::exec::{ExecError, ExecStreamEvent};
use serde::Serialize;
use tokio::sync::mpsc;

use crate::models::{ProxyMode, ProxyStatus, Server};
use crate::services::agent::types::{
    ProxyStatusReport, SWARM_NETWORK, TRAEFIK_CONTAINER, TRAEFIK_CONTAINER_DIR, TRAEFIK_HOST_DIR, TRAEFIK_IMAGE,
    TRAEFIK_NETWORK, parse_traefik_routes, render_legacy_traefik_config, render_traefik_config,
};
use crate::services::server_executor::{Route, ServerExecutor};
use crate::services::swarm;
use crate::services::swarm_stacks::{
    EDGE_NODE_LABEL, TRAEFIK_SERVICE, TRAEFIK_STACK, assert_host_ports, render_traefik_stack, stack_file,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProxyLifecycle {
    Start,
    Stop,
    Restart,
}

impl ProxyLifecycle {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }

    pub fn resulting_status(self) -> ProxyStatus {
        match self {
            Self::Start | Self::Restart => ProxyStatus::Running,
            Self::Stop => ProxyStatus::Stopped,
        }
    }
}

pub fn map_proxy_status(raw: &str) -> ProxyStatus {
    match raw {
        "running" => ProxyStatus::Running,
        "stopped" => ProxyStatus::Stopped,
        "not_installed" => ProxyStatus::NotInstalled,
        _ => ProxyStatus::Error,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TraefikFileTreeNode {
    pub name: String,
    /// What the tree shows; `name` stays the on-disk file name Traefik reads.
    pub display_name: String,
    pub relative_path: String,
    pub node_type: &'static str,
    pub size: u64,
    pub is_readonly: bool,
    pub modified_at: u64,
    pub children: Vec<TraefikFileTreeNode>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct TraefikFileContent {
    pub path: String,
    pub content: String,
    pub is_readonly: bool,
}

pub fn sanitize_traefik_path(relative_path: &str, for_write: bool) -> Result<(String, bool), String> {
    let decoded = urlencoding::decode(relative_path.trim()).map_err(|_| "Invalid file path.".to_string())?;
    let clean = decoded.trim_start_matches('/');
    if clean.is_empty() {
        return Err("File path is required.".to_string());
    }
    // A second layer of encoding (`%252e`) would survive one decode, so any leftover `%` is refused.
    if clean.contains(['\0', '\\', '%']) {
        return Err("Invalid file path.".to_string());
    }
    let path = Path::new(clean);
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::RootDir))
    {
        return Err("Path traversal is not allowed.".to_string());
    }

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or_default();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    if matches!(ext, "key" | "pem") || (ext == "json" && name.starts_with("acme")) {
        return Err("Private key files are not accessible.".to_string());
    }
    let is_yaml = matches!(ext, "yml" | "yaml");
    let is_readonly_ext = matches!(ext, "json" | "crt" | "log");

    if !is_yaml && !is_readonly_ext {
        return Err("Only .yml, .yaml, .json, .crt, and .log files are accessible.".to_string());
    }
    if for_write && !is_yaml {
        return Err("Only .yml and .yaml files can be modified.".to_string());
    }

    Ok((clean.to_string(), !is_yaml))
}

pub fn sanitize_traefik_directory(relative_path: &str) -> Result<String, String> {
    let clean = relative_path.trim().trim_matches('/');
    let hidden_or_empty = |segment: &str| segment.is_empty() || segment.starts_with('.');
    if clean.contains(['\0', '\\']) || clean.split('/').any(hidden_or_empty) {
        return Err("Invalid folder path.".to_string());
    }
    // `list_files` reads three levels, so a deeper folder could never hold a visible file.
    if clean.split('/').count() > 2 {
        return Err("Folders can be at most two levels deep.".to_string());
    }
    Ok(clean.to_string())
}

pub async fn create_directory(server: &Server, relative_path: &str) -> Result<String, String> {
    let clean = sanitize_traefik_directory(relative_path)?;
    let executor = ServerExecutor::new(server)?;
    let full_path = format!("{TRAEFIK_HOST_DIR}/{clean}");
    if exists(&executor, &full_path).await? {
        return Err(format!("{clean} already exists."));
    }
    run(&executor, "mkdir", &["-p", &full_path], b"", 20).await?;
    Ok(clean)
}

/// Replaces a file the panel generates under `dynamic/`, which Traefik reloads by itself.
pub(crate) async fn write_dynamic(executor: &ServerExecutor, name: &str, content: &str) -> Result<(), String> {
    let dir = format!("{TRAEFIK_HOST_DIR}/dynamic");
    run(executor, "mkdir", &["-p", &dir], b"", 20).await?;
    replace_file(executor, &format!("{dir}/{name}"), content).await
}

pub(crate) async fn remove_dynamic(executor: &ServerExecutor, name: &str) -> Result<(), String> {
    let path = format!("{TRAEFIK_HOST_DIR}/dynamic/{name}");
    if exists(executor, &path).await? {
        host_tool(executor, "rm", &["-f", &path]).await?;
    }
    Ok(())
}

/// Removes a user-editable YAML file; the static `traefik.yml` is never deletable.
pub async fn delete_file(server: &Server, relative_path: &str) -> Result<String, String> {
    let (clean, _) = sanitize_traefik_path(relative_path, true)?;
    if clean == "traefik.yml" {
        return Err("traefik.yml is the proxy's static config and cannot be deleted.".to_string());
    }
    let executor = ServerExecutor::new(server)?;
    let full_path = format!("{TRAEFIK_HOST_DIR}/{clean}");
    if !exists(&executor, &full_path).await? {
        return Err(format!("{clean} does not exist."));
    }
    host_tool(&executor, "rm", &["-f", &full_path]).await?;
    Ok(clean)
}

pub async fn list_files(server: &Server) -> Result<Vec<TraefikFileTreeNode>, String> {
    let executor = ServerExecutor::new(server)?;
    let exists = executor
        .exec("test", &["-d", TRAEFIK_HOST_DIR], b"", Duration::from_secs(20))
        .await?;
    if exists.code != 0 {
        return Ok(Vec::new());
    }

    let find = [
        TRAEFIK_HOST_DIR,
        "-mindepth",
        "1",
        "-maxdepth",
        "3",
        "(",
        "-type",
        "d",
        "-o",
        "-type",
        "f",
        "(",
        "-name",
        "*.yml",
        "-o",
        "-name",
        "*.yaml",
        "-o",
        "-name",
        "*.json",
        "-o",
        "-name",
        "*.crt",
        "-o",
        "-name",
        "*.log",
        ")",
        ")",
        "-exec",
        "stat",
        "-c",
        "%F\t%n\t%s\t%Y",
        "{}",
        "+",
    ];
    let stdout = host_tool(&executor, "find", &find).await?;
    let prefix = format!("{TRAEFIK_HOST_DIR}/");
    let mut entries: Vec<TreeEntry> = Vec::new();

    for line in stdout.lines() {
        let mut parts = line.splitn(4, '\t');
        let is_directory = parts.next() == Some("directory");
        let full_path = parts.next().unwrap_or_default().trim();
        let Some(rel) = full_path.strip_prefix(&prefix) else {
            continue;
        };
        let accessible = if is_directory {
            sanitize_traefik_directory(rel).is_ok()
        } else {
            sanitize_traefik_path(rel, false).is_ok()
        };
        if !accessible {
            continue;
        }
        let size = parts.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let modified_at = parts.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        entries.push(TreeEntry {
            path: rel.to_string(),
            is_directory,
            size,
            modified_at,
        });
    }

    let mut tree = build_file_tree(entries);
    if !tree.iter().any(|node| node.name == "dynamic") {
        tree.insert(0, directory_node("dynamic", "dynamic"));
    }
    Ok(tree)
}

pub async fn read_file(server: &Server, relative_path: &str) -> Result<TraefikFileContent, String> {
    let (clean, is_readonly) = sanitize_traefik_path(relative_path, false)?;
    let executor = ServerExecutor::new(server)?;
    let full_path = format!("{TRAEFIK_HOST_DIR}/{clean}");
    // Access logs grow without bound, so only their tail is shown.
    let content = if clean.ends_with(".log") {
        host_tool(&executor, "tail", &["-n", "2000", &full_path]).await?
    } else {
        host_tool(&executor, "cat", &[&full_path]).await?
    };
    Ok(TraefikFileContent {
        path: clean,
        content,
        is_readonly,
    })
}

pub async fn write_file(
    server: &Server,
    relative_path: &str,
    content: &str,
    skip_validation: bool,
    create_only: bool,
) -> Result<(), String> {
    let (clean, _) = sanitize_traefik_path(relative_path, true)?;
    if !skip_validation {
        validate_yaml(content)?;
    }
    let executor = ServerExecutor::new(server)?;
    let full_path = format!("{TRAEFIK_HOST_DIR}/{clean}");
    if create_only && exists(&executor, &full_path).await? {
        return Err(format!("{clean} already exists."));
    }
    let parent_dir = Path::new(&full_path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| TRAEFIK_HOST_DIR.to_string());

    run(&executor, "mkdir", &["-p", &parent_dir], b"", 20).await?;
    // Input trimming strips the final newline.
    replace_file(&executor, &full_path, &format!("{}\n", content.trim_end())).await
}

fn validate_yaml(content: &str) -> Result<(), String> {
    serde_yaml_ng::from_str::<serde_yaml_ng::Value>(content)
        .map(drop)
        .map_err(|error| format!("Invalid YAML: {error}"))
}

async fn exists(executor: &ServerExecutor, path: &str) -> Result<bool, String> {
    let test = executor
        .exec("test", &["-e", path], b"", Duration::from_secs(20))
        .await?;
    Ok(test.code == 0)
}

/// Keeps the previous version as `<file>.bak` and renames over the target so Traefik never reads a
/// partial file. The file provider loads neither `.bak` nor `.tmp`.
async fn replace_file(executor: &ServerExecutor, path: &str, content: &str) -> Result<(), String> {
    if exists(executor, path).await? {
        if host_tool(executor, "cat", &[path]).await? == content {
            return Ok(());
        }
        let backup = format!("{path}.bak");
        host_tool(executor, "cp", &["-p", path, &backup]).await?;
    }
    let staged = format!("{path}.tmp");
    run(executor, "tee", &[&staged], content.as_bytes(), 20).await?;
    host_tool(executor, "mv", &["-f", &staged, path]).await?;
    Ok(())
}

/// Runs a program that is not on the host's exec allow-list (`cat`, `find`, `touch`...) inside the
/// Traefik image with the proxy directory mounted at the same path. Over SSH it runs directly.
async fn host_tool(executor: &ServerExecutor, program: &str, args: &[&str]) -> Result<String, String> {
    let output = match executor.route() {
        Route::Ssh => executor.exec(program, args, b"", Duration::from_secs(20)).await?,
        Route::Grpc => return in_traefik_image(executor, program, args).await,
    };
    output.into_success()
}

async fn in_traefik_image(executor: &ServerExecutor, program: &str, args: &[&str]) -> Result<String, String> {
    let output = executor
        .docker(Duration::from_secs(120))
        .containers()
        .create(TRAEFIK_IMAGE)
        .rm()
        .entrypoint([program])
        .mount(Mount::bind(TRAEFIK_HOST_DIR, TRAEFIK_HOST_DIR))
        .command(args.iter().copied())
        .run()
        .await
        .map_err(|error| error.to_string())?;
    Ok(output.stdout)
}

async fn run(
    executor: &ServerExecutor,
    program: &str,
    args: &[&str],
    stdin: &[u8],
    timeout_seconds: u64,
) -> Result<String, String> {
    executor
        .exec(program, args, stdin, Duration::from_secs(timeout_seconds))
        .await?
        .into_success()
}

struct TreeEntry {
    path: String,
    is_directory: bool,
    size: u64,
    modified_at: u64,
}

fn build_file_tree(entries: Vec<TreeEntry>) -> Vec<TraefikFileTreeNode> {
    let mut root: Vec<TraefikFileTreeNode> = Vec::new();

    for entry in entries {
        let segments: Vec<&str> = entry.path.split('/').filter(|s| !s.is_empty()).collect();
        insert_tree_node(&mut root, &segments, "", &entry);
    }

    sort_tree(&mut root);
    root
}

fn insert_tree_node(nodes: &mut Vec<TraefikFileTreeNode>, segments: &[&str], prefix: &str, entry: &TreeEntry) {
    let Some((&head, rest)) = segments.split_first() else {
        return;
    };
    let rel_path = if prefix.is_empty() {
        head.to_string()
    } else {
        format!("{prefix}/{head}")
    };

    if rest.is_empty() && !entry.is_directory {
        nodes.push(TraefikFileTreeNode {
            name: head.to_string(),
            display_name: head.to_string(),
            relative_path: rel_path,
            node_type: "file",
            size: entry.size,
            is_readonly: !(head.ends_with(".yml") || head.ends_with(".yaml")),
            modified_at: entry.modified_at,
            children: Vec::new(),
        });
        return;
    }

    let pos = nodes
        .iter()
        .position(|n| n.node_type == "directory" && n.name == head)
        .unwrap_or_else(|| {
            nodes.push(directory_node(head, &rel_path));
            nodes.len() - 1
        });

    insert_tree_node(&mut nodes[pos].children, rest, &rel_path, entry);
}

fn directory_node(name: &str, relative_path: &str) -> TraefikFileTreeNode {
    TraefikFileTreeNode {
        name: name.to_string(),
        display_name: name.to_string(),
        relative_path: relative_path.to_string(),
        node_type: "directory",
        size: 0,
        is_readonly: false,
        modified_at: 0,
        children: Vec::new(),
    }
}

fn sort_tree(nodes: &mut [TraefikFileTreeNode]) {
    nodes.sort_by(|a, b| {
        let a_dir = a.node_type == "directory";
        let b_dir = b.node_type == "directory";
        b_dir.cmp(&a_dir).then_with(|| a.name.cmp(&b.name))
    });
    for node in nodes {
        if !node.children.is_empty() {
            sort_tree(&mut node.children);
        }
    }
}

/// The proxy as a Swarm service: running when a task is, stopped when none is wanted.
async fn swarm_service_state(docker: &DockerCli) -> Result<(String, Option<String>), String> {
    let service = match docker.services().inspect(TRAEFIK_SERVICE).await {
        Ok(service) => service,
        Err(ExecError::CommandFailed { .. }) => return Ok(("not_installed".to_string(), None)),
        Err(error) => return Err(error.to_string()),
    };
    let image = service.spec.task_template["ContainerSpec"]["Image"]
        .as_str()
        .map(|image| image.split('@').next().unwrap_or(image).to_string());
    let tasks = docker
        .services()
        .ps(TRAEFIK_SERVICE)
        .filter(TaskFilter::desired_state(TaskDesiredState::Running))
        .run_json()
        .await
        .map_err(|error| error.to_string())?;
    let status = if tasks.is_empty() {
        "stopped"
    } else if tasks.iter().any(|task| task.current_state.starts_with("Running")) {
        "running"
    } else {
        "error"
    };

    Ok((status.to_string(), image))
}

pub async fn status(server: &Server) -> Result<ProxyStatusReport, String> {
    let executor = ServerExecutor::new(server)?;
    let docker = executor.docker(Duration::from_secs(20));
    let containers = docker.containers();
    let line = if server.proxy_runtime() == ProxyMode::SwarmService {
        String::new()
    } else {
        match containers
            .inspect_cmd(TRAEFIK_CONTAINER)
            .format("{{.State.Status}}\t{{.Config.Image}}\t{{.State.StartedAt}}")
            .run()
            .await
        {
            Ok(output) => output.stdout,
            Err(ExecError::CommandFailed { .. }) => String::new(),
            Err(error) => return Err(error.to_string()),
        }
    };
    let line = line.trim();
    let (status, image, started_at) = if server.proxy_runtime() == ProxyMode::SwarmService {
        let (status, image) = swarm_service_state(&docker).await?;
        (status, image, None)
    } else if line.is_empty() {
        ("not_installed".to_string(), None, None)
    } else {
        let mut parts = line.splitn(3, '\t');
        let mapped = match parts.next().unwrap_or_default().trim() {
            "running" => "running",
            "exited" | "created" | "paused" | "dead" => "stopped",
            _ => "error",
        };
        let mut next = || {
            parts
                .next()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        };
        let image = next();
        let started_at = next();
        (mapped.to_string(), image, started_at)
    };

    let routes = containers
        .ps()
        .filter(ContainerFilter::label("traefik.enable", "true"))
        .format("{{.Names}}\t{{.Image}}\t{{.Status}}\t{{.Labels}}")
        .run()
        .await
        .map(|out| parse_traefik_routes(&out.stdout))
        .unwrap_or_default();

    Ok(ProxyStatusReport {
        status,
        image,
        started_at,
        routes,
    })
}

/// Gets Traefik running: a running proxy is left alone unless it cannot serve the panel's files or still
/// has an outdated generated config, and a stopped one is started as is. Resolves to whether anything
/// was started.
pub async fn ensure(server: &Server) -> Result<bool, String> {
    ensure_network(&ServerExecutor::new(server)?.docker(Duration::from_secs(30))).await?;
    let swarm_service = server.proxy_runtime() == ProxyMode::SwarmService;
    match status(server).await?.status.as_str() {
        "running" if (swarm_service || mounts_panel_dir(server).await?) && !has_outdated_config(server).await? => {
            return Ok(false);
        }
        "stopped" => {
            lifecycle(server, ProxyLifecycle::Start).await?;
        }
        _ => {
            apply(
                server,
                server.proxy_acme_email.as_deref(),
                server.proxy_https_enabled,
                server.proxy_http_redirect,
                server.proxy_config_yml.as_deref(),
            )
            .await?;
        }
    }
    Ok(true)
}

/// A container left by another install reads its own directory, so every domain written here would 404.
async fn mounts_panel_dir(server: &Server) -> Result<bool, String> {
    let mounts = ServerExecutor::new(server)?
        .docker(Duration::from_secs(20))
        .containers()
        .inspect_cmd(TRAEFIK_CONTAINER)
        .format("{{range .Mounts}}{{println .Source .Destination}}{{end}}")
        .run()
        .await
        .map_err(|error| error.to_string())?
        .stdout;
    Ok(mounts.trim().is_empty()
        || mounts.lines().any(|line| {
            line.split_once(' ').is_some_and(|(source, destination)| {
                source.ends_with(TRAEFIK_HOST_DIR) && destination == TRAEFIK_CONTAINER_DIR
            })
        }))
}

/// Only an untouched generated file counts, so hand edits are never replaced.
async fn has_outdated_config(server: &Server) -> Result<bool, String> {
    if server
        .proxy_config_yml
        .as_deref()
        .is_some_and(|yml| !yml.trim().is_empty())
    {
        return Ok(false);
    }
    let executor = ServerExecutor::new(server)?;
    let path = format!("{TRAEFIK_HOST_DIR}/traefik.yml");
    if !exists(&executor, &path).await? {
        return Ok(false);
    }
    let content = host_tool(&executor, "cat", &[&path]).await?;
    let (email, https) = (server.proxy_acme_email.as_deref(), server.proxy_https_enabled);
    let swarm = server.traefik_swarm_provider();
    Ok(
        content != render_traefik_config(email, https, server.proxy_http_redirect, swarm)
            && [true, false].into_iter().any(|redirect| {
                content == render_traefik_config(email, https, redirect, swarm)
                    || (!swarm && content == render_legacy_traefik_config(email, https, redirect))
            }),
    )
}

pub(crate) async fn ensure_network(docker: &DockerCli) -> Result<(), String> {
    let networks = docker.networks();
    match networks.inspect_cmd(TRAEFIK_NETWORK).run().await {
        Ok(_) => Ok(()),
        Err(ExecError::CommandFailed { .. }) => match networks.create(TRAEFIK_NETWORK).run().await {
            Ok(_) => Ok(()),
            // A concurrent deployment created it between the inspect and the create.
            Err(ExecError::CommandFailed { stderr, .. }) if stderr.contains("already exists") => Ok(()),
            Err(error) => Err(error.to_string()),
        },
        Err(error) => Err(error.to_string()),
    }
}

pub async fn apply(
    server: &Server,
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    config_yml: Option<&str>,
) -> Result<String, String> {
    match server.proxy_runtime() {
        ProxyMode::Container => apply_container(server, acme_email, https_enabled, http_redirect, config_yml).await,
        ProxyMode::SwarmService => {
            apply_swarm_service(server, acme_email, https_enabled, http_redirect, config_yml).await
        }
    }
}

fn config_text(
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    config_yml: Option<&str>,
    swarm: bool,
) -> String {
    match config_yml.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => format!("{custom}\n"),
        None => render_traefik_config(acme_email, https_enabled, http_redirect, swarm),
    }
}

/// Writes what both runtimes read from the proxy directory: the static config, the default
/// middlewares, the log directory and a private certificate store.
async fn stage_host_files(executor: &ServerExecutor, config_content: &str) -> Result<(), String> {
    let yml_path = format!("{TRAEFIK_HOST_DIR}/traefik.yml");
    let acme_path = format!("{TRAEFIK_HOST_DIR}/acme.json");
    let dynamic_dir = format!("{TRAEFIK_HOST_DIR}/dynamic");
    ensure_network(&executor.docker(Duration::from_secs(30))).await?;
    run(executor, "mkdir", &["-p", &dynamic_dir], b"", 20).await?;
    let middlewares_path = format!("{dynamic_dir}/middlewares.yml");
    if !exists(executor, &middlewares_path).await? {
        replace_file(
            executor,
            &middlewares_path,
            &platform::utils::setup::traefik::default_middlewares(),
        )
        .await?;
    }
    let builders = executor.builders(Duration::from_secs(20));
    OsCli::new(&builders)
        .dir(format!("{TRAEFIK_HOST_DIR}/logs"))
        .create()
        .parents(true)
        .run()
        .await
        .map_err(|error| error.to_string())?;
    replace_file(executor, &yml_path, config_content).await?;
    in_traefik_image(executor, "touch", &[&acme_path]).await?;
    in_traefik_image(executor, "chmod", &["600", &acme_path]).await?;
    Ok(())
}

/// A missing container is the normal first-run case, so a failed `rm` is not an error.
async fn remove_container(executor: &ServerExecutor) -> Result<(), String> {
    let removed = executor
        .docker(Duration::from_secs(30))
        .container(TRAEFIK_CONTAINER)
        .remove()
        .force()
        .run()
        .await;
    match removed {
        Err(error) if !matches!(error, ExecError::CommandFailed { .. }) => Err(error.to_string()),
        _ => Ok(()),
    }
}

async fn apply_container(
    server: &Server,
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    config_yml: Option<&str>,
) -> Result<String, String> {
    let executor = ServerExecutor::new(server)?;
    let swarm = server.traefik_swarm_provider();
    let config_content = config_text(acme_email, https_enabled, http_redirect, config_yml, swarm);
    stage_host_files(&executor, &config_content).await?;
    if swarm {
        swarm::ensure_overlay_networks(&executor.docker(Duration::from_secs(60))).await?;
    }
    remove_container(&executor).await?;
    let docker = executor.docker(Duration::from_secs(90));
    docker
        .containers()
        .create(TRAEFIK_IMAGE)
        .detach()
        .name(TRAEFIK_CONTAINER)
        .restart(RestartPolicy::UnlessStopped)
        .network(TRAEFIK_NETWORK)
        .publish(Port::tcp(80, 80))
        .publish(Port::tcp(443, 443))
        .mount(Mount::bind_ro("/var/run/docker.sock", "/var/run/docker.sock"))
        .mount(Mount::bind(TRAEFIK_HOST_DIR, TRAEFIK_CONTAINER_DIR))
        .run()
        .await
        .map_err(|error| error.to_string())?;
    if swarm {
        docker
            .networks()
            .connect(SWARM_NETWORK, TRAEFIK_CONTAINER)
            .run()
            .await
            .map_err(|error| error.to_string())?;
    }

    Ok(match executor.route() {
        Route::Grpc => "Traefik applied via the gRPC host.",
        Route::Ssh => "Traefik applied over SSH.",
    }
    .into())
}

/// Runs Traefik as a one-replica Swarm service on this manager, which must be the Swarm's own
/// server: the container is removed only after the stack file is staged, and brought back if the
/// service does not come up with 80/443 published in `host` mode.
pub async fn apply_swarm_service(
    server: &Server,
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    config_yml: Option<&str>,
) -> Result<String, String> {
    let executor = ServerExecutor::new(server)?;
    let docker = executor.docker(Duration::from_secs(60));
    let status = swarm::status(&docker).await?;
    if !status.manager {
        return Err("Traefik can run as a Swarm service only on a Swarm manager.".to_string());
    }
    swarm::ensure_overlay_networks(&docker).await?;

    let config_content = config_text(acme_email, https_enabled, http_redirect, config_yml, true);
    stage_host_files(&executor, &config_content).await?;
    let edge = edge_labelled(&docker, &status).await;
    stage_stack_file(&executor, &render_traefik_stack(edge)).await?;

    remove_container(&executor).await?;
    let deployed = match ports_in_use(&executor).await {
        Some(port) => Err(format!("Port {port} is already in use on this server.")),
        None => deploy_traefik_stack(&executor).await,
    };
    if let Err(error) = deployed {
        let rolled_back =
            restore_container(server, &executor, acme_email, https_enabled, http_redirect, config_yml).await;
        return Err(match rolled_back {
            Ok(()) => format!("{error} The previous Traefik container was restored."),
            Err(restore) => format!("{error} Restoring the previous Traefik container also failed: {restore}"),
        });
    }

    Ok("Traefik is running as the Swarm service openoxide-traefik.".to_string())
}

/// Moves Traefik back to a plain container, the reverse of [`apply_swarm_service`].
pub async fn apply_container_from_swarm(
    server: &Server,
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    config_yml: Option<&str>,
) -> Result<String, String> {
    let executor = ServerExecutor::new(server)?;
    let docker = executor.docker(Duration::from_secs(60));
    remove_stack(&docker).await?;
    apply_container(server, acme_email, https_enabled, http_redirect, config_yml).await
}

async fn restore_container(
    server: &Server,
    executor: &ServerExecutor,
    acme_email: Option<&str>,
    https_enabled: bool,
    http_redirect: bool,
    config_yml: Option<&str>,
) -> Result<(), String> {
    remove_stack(&executor.docker(Duration::from_secs(60))).await?;
    apply_container(server, acme_email, https_enabled, http_redirect, config_yml)
        .await
        .map(drop)
}

async fn remove_stack(docker: &DockerCli) -> Result<(), String> {
    match docker.stacks().remove(TRAEFIK_STACK).run().await {
        Ok(_) | Err(ExecError::CommandFailed { .. }) => {}
        Err(error) => return Err(error.to_string()),
    }
    // Swarm releases the host ports a moment after the command returns.
    for _ in 0..30 {
        if docker.services().inspect(TRAEFIK_SERVICE).await.is_err() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    Ok(())
}

/// Whether the operator marked an edge node, which then also has to hold the proxy.
async fn edge_labelled(docker: &DockerCli, status: &swarm::SwarmStatus) -> bool {
    swarm::nodes(docker, status.node_id.as_deref())
        .await
        .is_ok_and(|nodes| {
            nodes.iter().any(|node| {
                node.role == NodeRole::Manager && node.labels.get(EDGE_NODE_LABEL).is_some_and(|v| v == "true")
            })
        })
}

/// A port 80 or 443 listener left on the host once the old container is gone. `None` when none is
/// found or the host does not allow looking.
async fn ports_in_use(executor: &ServerExecutor) -> Option<u16> {
    let builders = executor.builders(Duration::from_secs(20));
    let listening = OsCli::new(&builders)
        .network()
        .listen_ports_detailed()
        .run()
        .await
        .ok()?
        .stdout;
    listening
        .lines()
        .filter(|line| line.starts_with("tcp") || line.contains("LISTEN"))
        .filter_map(|line| line.split_whitespace().nth(3))
        .find_map(|local| match local.rsplit_once(':')?.1 {
            "80" => Some(80),
            "443" => Some(443),
            _ => None,
        })
}

async fn stage_stack_file(executor: &ServerExecutor, content: &str) -> Result<(), String> {
    let path = stack_file(TRAEFIK_STACK);
    let builders = executor.builders(Duration::from_secs(20));
    let cli = OsCli::new(&builders);
    if let Some((dir, _)) = path.rsplit_once('/') {
        cli.dir_api()
            .dir(dir)
            .create()
            .with_parents()
            .run()
            .await
            .map_err(|error| format!("mkdir {dir} failed: {error}"))?;
    }
    cli.file_api()
        .file(&path)
        .write(content)
        .execute()
        .await
        .map(drop)
        .map_err(|error| format!("write {path} failed: {error}"))
}

async fn deploy_traefik_stack(executor: &ServerExecutor) -> Result<(), String> {
    let docker = executor.docker(Duration::from_secs(120));
    docker
        .stacks()
        .deploy(TRAEFIK_STACK)
        .compose_file(stack_file(TRAEFIK_STACK))
        .prune()
        .with_registry_auth()
        .run()
        .await
        .map_err(|error| format!("docker stack deploy failed: {error}"))?;

    wait_for_task(&docker).await?;
    let service = docker
        .services()
        .inspect(TRAEFIK_SERVICE)
        .await
        .map_err(|error| error.to_string())?;
    assert_host_ports(&service.endpoint.ports)
}

/// Waits for Traefik's task to run, giving up on a task Swarm rejected or that keeps failing.
async fn wait_for_task(docker: &DockerCli) -> Result<(), String> {
    let mut last = String::new();
    for _ in 0..45 {
        let tasks = docker
            .services()
            .ps(TRAEFIK_SERVICE)
            .filter(TaskFilter::desired_state(TaskDesiredState::Running))
            .run_json()
            .await
            .map_err(|error| error.to_string())?;
        if tasks.iter().any(|task| task.current_state.starts_with("Running")) {
            return Ok(());
        }
        if let Some(task) = tasks
            .iter()
            .find(|task| task.current_state.starts_with("Rejected") || task.current_state.starts_with("Failed"))
        {
            return Err(format!("Traefik's task did not start: {}", task.error));
        }
        last = tasks
            .first()
            .map(|task| task.current_state.clone())
            .unwrap_or_else(|| "no task scheduled".to_string());
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    Err(format!("Traefik's task did not reach Running in time ({last})."))
}

pub async fn lifecycle(server: &Server, action: ProxyLifecycle) -> Result<String, String> {
    let executor = ServerExecutor::new(server)?;
    let docker = executor.docker(Duration::from_secs(30));
    if server.proxy_runtime() == ProxyMode::SwarmService {
        let output = match action {
            ProxyLifecycle::Start => docker.services().scale().service(TRAEFIK_SERVICE, 1).run().await,
            ProxyLifecycle::Stop => docker.services().scale().service(TRAEFIK_SERVICE, 0).run().await,
            ProxyLifecycle::Restart => docker.services().update(TRAEFIK_SERVICE).force().run().await,
        };
        return output.map(|output| output.stdout).map_err(|error| error.to_string());
    }
    let container = docker.container(TRAEFIK_CONTAINER);
    let output = match action {
        ProxyLifecycle::Start => container.start().run().await,
        ProxyLifecycle::Stop => container.stop().run().await,
        ProxyLifecycle::Restart => container.restart().run().await,
    };
    output.map(|output| output.stdout).map_err(|error| error.to_string())
}

pub async fn stream_logs(server: &Server, tail: u32, tx: mpsc::Sender<ExecStreamEvent>) -> Result<(), String> {
    let executor = ServerExecutor::new(server)?;
    let docker = executor.docker(Duration::from_secs(30));
    let status = if server.proxy_runtime() == ProxyMode::SwarmService {
        docker
            .services()
            .logs(TRAEFIK_SERVICE)
            .tail(tail.min(5000).to_string())
            .stream(tx)
            .await
    } else {
        docker
            .container(TRAEFIK_CONTAINER)
            .logs()
            .tail(tail.min(5000) as usize)
            .stream(tx)
            .await
    }
    .map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("docker logs exited with {}", status.code().unwrap_or(1)))
    }
}

/// Relabels `openoxide-svc-{id}.yml` / `openoxide-cert-{id}.yml` as `svc-{id}-{name}.yml` so the
/// tree says which record a file belongs to; the on-disk names are untouched.
pub fn label_managed_files(
    nodes: &mut [TraefikFileTreeNode],
    services: &std::collections::HashMap<u64, String>,
    certificates: &std::collections::HashMap<u64, String>,
) {
    for node in nodes {
        label_managed_files(&mut node.children, services, certificates);
        if node.node_type != "file" {
            continue;
        }
        let managed = [
            ("openoxide-svc-", "svc", services),
            ("openoxide-cert-", "cert", certificates),
        ];
        for (prefix, label, names) in managed {
            let Some(id) = node
                .name
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(".yml"))
            else {
                continue;
            };
            if let Some(name) = id.parse::<u64>().ok().and_then(|id| names.get(&id)) {
                node.display_name = format!("{label}-{id}-{}.yml", slug(name));
            }
        }
    }
}

fn slug(name: &str) -> String {
    let slug: String = name
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    slug.split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}
