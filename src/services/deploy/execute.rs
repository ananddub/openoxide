use laravel::storage;
use os::OsCli;
use os::archive::tar::TarCompression;
use os::docker::DockerCli;
use os::exec::{CommandExecutor, ExecError};
use os::file::FileMode;
use os::git::types::GitAuth;
use tokio_util::sync::CancellationToken;

use super::archive::{self, ArchiveKind, MAX_ARCHIVE_BYTES};
use super::plan::{ComposePlan, ComposeSource, ContainerPlan, DeployPlan, DropSource, Released};
use super::registry::RegistryLogin;
use super::rollout::{STARTUP_LOG_LINES, Swap, roll_out, sync_repository};
use super::source::RepositoryAuth;
use super::stack::{self, is_stale_network_error};
use crate::jobs::deploy_log::DeployLog;
use crate::services::proxy::ensure_network;
use crate::services::server_executor::ServerExecutor;

const KEY_DIR: &str = "/opt/openoxide/keys";

async fn ensure_dir(cli: &OsCli<'_>, dir: &str) -> Result<(), String> {
    let out = cli
        .dir_api()
        .dir(dir)
        .create()
        .with_parents()
        .run()
        .await
        .map_err(|e| format!("mkdir failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("mkdir failed: {}", out.stderr));
    }
    Ok(())
}

async fn write_remote_file(cli: &OsCli<'_>, path: &str, content: &str) -> Result<(), String> {
    let out = cli
        .file_api()
        .file(path)
        .write(content)
        .execute()
        .await
        .map_err(|e| format!("write {path} failed: {e}"))?;
    if !out.status.success() {
        return Err(format!("write {path} failed: {}", out.stderr));
    }
    Ok(())
}

async fn write_mount_files(cli: &OsCli<'_>, container: &ContainerPlan) -> Result<(), String> {
    for (path, content) in &container.options.files {
        if let Some((dir, _)) = path.rsplit_once('/') {
            ensure_dir(cli, dir).await?;
        }
        write_remote_file(cli, path, content).await?;
    }
    Ok(())
}

/// A failed pull is not fatal: `docker run` can still use a cached image, and reports a missing one.
async fn pull_image(docker: &DockerCli, image: &str, log: &mut DeployLog) {
    log.step(format!("Pulling image {image}")).await;
    match docker.images().pull(image).pull().await {
        Ok(out) => {
            log.output(&out.stdout);
            log.output(&out.stderr);
        }
        Err(error) => log.output(&format!("Pull failed, trying the image already on the host: {error}")),
    }
}

/// Puts the provider's SSH key, if that is how it authenticates, on the host and returns what git
/// needs to use it.
async fn git_auth(cli: &OsCli<'_>, auth: Option<&RepositoryAuth>) -> Result<Option<GitAuth>, String> {
    Ok(match auth {
        None => None,
        Some(RepositoryAuth::Token { token, .. }) => Some(GitAuth::Token(token.clone())),
        Some(RepositoryAuth::SshKey { provider_id, key }) => {
            ensure_dir(cli, KEY_DIR).await?;
            let path = format!("{KEY_DIR}/git-{provider_id}");
            cli.file_api()
                .file(path.as_str())
                .write_stdin()
                .mode(FileMode::OwnerReadWrite)
                .execute(format!("{}\n", key.trim_end()))
                .await
                .map_err(|e| format!("writing the deploy key failed: {e}"))?;
            Some(GitAuth::SshKey(path))
        }
    })
}

fn repository_url<'a>(configured: &'a str, auth: Option<&'a RepositoryAuth>) -> &'a str {
    match auth {
        // A token cannot authenticate an SSH remote, so the HTTPS form is fetched instead.
        Some(RepositoryAuth::Token { url, .. }) => url,
        _ => configured,
    }
}

/// Replaces `dir` with the contents of the uploaded archive. The archive is checked again here and
/// sent to the host over the server's own link (gRPC upload, or SSH), and the copy sent is removed
/// whether or not it unpacked.
async fn unpack_drop(
    cli: &OsCli<'_>,
    uploader: &ServerExecutor,
    dir: &str,
    source: &DropSource,
    log: &mut DeployLog,
) -> Result<(), String> {
    let bytes = storage::get_with_limit(&source.archive, MAX_ARCHIVE_BYTES as u64)
        .await
        .map_err(|e| format!("The uploaded archive could not be read. Upload it again. ({e})"))?;
    archive::inspect(&bytes)?;

    log.step(format!("Unpacking the uploaded archive into {dir}")).await;
    cli.dir_api()
        .dir(dir)
        .delete()
        .run()
        .await
        .map_err(|e| format!("Clearing {dir} failed: {e}"))?;
    ensure_dir(cli, dir).await?;

    let remote = format!("{dir}.upload.{}", source.kind.extension());
    let unpacked = async {
        uploader
            .upload(&remote, bytes.to_vec())
            .await
            .map_err(|e| format!("Uploading the archive failed: {e}"))?;
        let archive = cli.archive(remote.as_str());
        match source.kind {
            ArchiveKind::Zip => archive
                .zip()
                .extract_to(dir)
                .overwrite()
                .quiet()
                .run()
                .await
                .map(drop)
                .map_err(|e| e.to_string()),
            kind => archive
                .tar()
                .compression(if kind == ArchiveKind::TarGz {
                    TarCompression::Gzip
                } else {
                    TarCompression::None
                })
                .extract_to(dir)
                .run()
                .await
                .map(drop)
                .map_err(|e| e.to_string()),
        }
        .map_err(|e| format!("Unpacking the archive failed: {e}"))
    }
    .await;
    // Nothing more can be done about a leftover copy, and the result that matters is the unpacking.
    let _ = cli.file_api().file(remote.as_str()).delete().run().await;
    unpacked
}

/// A repository's compose file may read `.env` from its own directory, so the service's variables go
/// there too. A committed `.env` survives when the service has none.
async fn write_adjacent_env(cli: &OsCli<'_>, compose: &ComposePlan) -> Result<(), String> {
    let Some((dir, _)) = compose.file.rsplit_once('/') else {
        return Ok(());
    };
    let path = format!("{dir}/.env");
    if compose.env_file.trim().is_empty() {
        match cli.file_api().file(path.as_str()).exists().run().await {
            Ok(out) if out.status.success() => return Ok(()),
            Ok(_) | Err(ExecError::CommandFailed { .. }) => {}
            Err(error) => return Err(format!("Could not inspect {path}: {error}")),
        }
    }
    write_remote_file(cli, &path, &compose.env_file).await
}

async fn report_compose(docker: &DockerCli, plan: &ComposePlan, log: &mut DeployLog) {
    log.step("Service status").await;
    let compose = docker.compose();
    let ps = compose
        .ps()
        .project(&plan.project)
        .file(&plan.file)
        .env_file(&plan.env_path);
    match ps.all().run().await {
        Ok(out) => log.output(&out.stdout),
        Err(error) => log.output(&format!("Could not read service status: {error}")),
    }

    log.step(format!("Service logs (last {STARTUP_LOG_LINES} lines each)"))
        .await;
    let logs = compose
        .logs_all()
        .project(&plan.project)
        .file(&plan.file)
        .env_file(&plan.env_path)
        .no_color()
        .tail(STARTUP_LOG_LINES);
    match logs.output().await {
        Ok(out) => {
            log.output(&out.stdout);
            log.output(&out.stderr);
        }
        Err(error) => log.output(&format!("Could not read service logs: {error}")),
    }
}

async fn compose_up(docker: &DockerCli, compose: &ComposePlan, log: &mut DeployLog) -> Result<(), String> {
    let compose_cli = docker.compose();
    let out = if compose.command.is_empty() {
        log.step("Running docker compose up").await;
        let up = || {
            let mut up = compose_cli
                .up()
                .project(&compose.project)
                .file(&compose.file)
                .env_file(&compose.env_path)
                .detach()
                .remove_orphans();
            // Images built from the repository would otherwise be reused from the last commit.
            if matches!(compose.source, ComposeSource::Git { .. }) {
                up = up.build();
            }
            if compose.pull {
                up = up.pull_always();
            }
            up
        };
        match up().run().await {
            Err(ExecError::CommandFailed { stderr, .. }) if is_stale_network_error(&stderr) => {
                log.step("Containers are attached to a deleted network; removing them (volumes are kept)")
                    .await;
                compose_cli
                    .down()
                    .project(&compose.project)
                    .file(&compose.file)
                    .env_file(&compose.env_path)
                    .remove_orphans()
                    .run()
                    .await
                    .map_err(|e| format!("docker compose down failed: {e}"))?;
                log.step("Running docker compose up again").await;
                up().run().await.map_err(|e| format!("docker compose up failed: {e}"))?
            }
            result => result.map_err(|e| format!("docker compose up failed: {e}"))?,
        }
    } else {
        log.step(format!(
            "Running custom command: docker compose {}",
            compose.command.join(" ")
        ))
        .await;
        compose_cli
            .custom(compose.command.iter().cloned())
            .project(&compose.project)
            .file(&compose.file)
            .env_file(&compose.env_path)
            .run()
            .await
            .map_err(|e| format!("docker compose command failed: {e}"))?
    };
    log.output(&out.stdout);
    log.output(&out.stderr);

    report_compose(docker, compose, log).await;
    log.step("Compose stack started").await;
    Ok(())
}

fn ready_summary(plan: &ContainerPlan) -> String {
    let host = plan.publish.host_ip.unwrap_or("0.0.0.0");
    format!(
        "Ready: {} is up, {host}:{} -> container port {}",
        plan.name, plan.publish.host, plan.publish.container
    )
}

pub(crate) async fn registry_sign_in(
    registry: &RegistryLogin,
    executor: &CommandExecutor,
    log: &mut DeployLog,
) -> Result<(), String> {
    log.step(format!("Signing in to registry {}", registry.host)).await;
    docker_login(registry, executor).await
}

pub(crate) async fn docker_login(registry: &RegistryLogin, executor: &CommandExecutor) -> Result<(), String> {
    let cli = OsCli::new(executor);
    let docker = cli.docker();
    let mut login = docker
        .system()
        .login()
        .username(&registry.username)
        .password(&registry.password);
    // Docker Hub is the CLI's default and rejects its own host name here.
    if registry.host != "docker.io" {
        login = login.registry(&registry.host);
    }
    login.run().await.map_err(|e| format!("docker login failed: {e}"))?;
    Ok(())
}

/// Logs as it goes, so a failed step still shows what ran before it.
pub(crate) async fn execute(
    plan: &DeployPlan,
    executor: &CommandExecutor,
    auth: Option<&RepositoryAuth>,
    swap: &Swap,
    uploader: &ServerExecutor,
    log: &mut DeployLog,
) -> Result<(), String> {
    let cli = OsCli::new(executor);
    let docker = cli.docker();

    match plan {
        DeployPlan::App {
            dir,
            repo_url,
            branch,
            submodules,
            drop,
            build,
            builder,
            notes,
            container,
        } => {
            if let Some(source) = drop {
                unpack_drop(&cli, uploader, dir, source, log).await?;
            } else {
                log.step(format!("Fetching branch {branch} into {dir}")).await;
                ensure_dir(&cli, dir).await?;
                let git_auth = git_auth(&cli, auth).await?;
                let url = repository_url(repo_url, auth);
                log.output(&sync_repository(&cli, dir, url, branch, *submodules, git_auth.as_ref()).await?);
            }

            log.step(format!("Building image {} with {builder}", container.image))
                .await;
            for note in notes {
                log.output(note);
            }
            // Cancelling a deployment drops this future, which stops the command.
            build
                .run_with(executor, &CancellationToken::new(), |out| {
                    log.output(&out.stdout);
                    log.output(&out.stderr);
                })
                .await
                .map_err(|e| format!("{builder} build failed: {e}"))?;

            ensure_network(&docker).await?;
            write_mount_files(&cli, container).await?;
            roll_out(&docker, container, swap, log).await?;
            log.step(ready_summary(container)).await;
        }
        DeployPlan::Compose(compose) => {
            ensure_dir(&cli, &compose.dir).await?;
            write_remote_file(&cli, &compose.env_path, &compose.env_file).await?;
            match &compose.source {
                ComposeSource::Raw { yaml } => {
                    log.step(format!("Writing docker-compose.yml and .env to {}", compose.dir))
                        .await;
                    write_remote_file(&cli, &compose.file, yaml).await?;
                }
                ComposeSource::Git {
                    repo_url,
                    branch,
                    checkout,
                    submodules,
                } => {
                    log.step(format!("Fetching branch {branch} into {checkout}")).await;
                    ensure_dir(&cli, checkout).await?;
                    let git_auth = git_auth(&cli, auth).await?;
                    let url = repository_url(repo_url, auth);
                    log.output(&sync_repository(&cli, checkout, url, branch, *submodules, git_auth.as_ref()).await?);
                    if let Some(revision) = &compose.revision {
                        log.step(format!("Checking out commit {revision}")).await;
                        Clone::clone(&cli.git())
                            .with_repository(checkout.as_str())
                            .checkout()
                            .force()
                            .create_or_reset(branch)
                            .start_point(revision)
                            .run()
                            .await
                            .map_err(|e| format!("git checkout failed: {e}"))?;
                    }
                    write_adjacent_env(&cli, compose).await?;
                }
            }

            if !compose.files.is_empty() {
                let files = format!("{}/files", compose.dir);
                log.step(format!("Writing config files to {files}")).await;
                ensure_dir(&cli, &files).await?;
                for (name, content) in &compose.files {
                    write_remote_file(&cli, &format!("{files}/{name}"), content).await?;
                }
            }

            if compose.stack {
                stack::deploy(&docker, compose, log).await?;
            } else {
                stack::remove_previous(&docker, &compose.project, log).await?;
                compose_up(&docker, compose, log).await?;
            }
        }
        DeployPlan::Image { container } => {
            ensure_network(&docker).await?;
            // Pulled before the rollout so the old container keeps serving during the download.
            pull_image(&docker, &container.image, log).await;
            write_mount_files(&cli, container).await?;
            roll_out(&docker, container, swap, log).await?;
            log.step(ready_summary(container)).await;
        }
        DeployPlan::Release { container } => {
            log.step(format!("Rolling back to image {}", container.image)).await;
            docker
                .image(&container.image)
                .inspect()
                .await
                .map_err(|e| format!("The image is no longer on this server: {e}"))?;
            ensure_network(&docker).await?;
            write_mount_files(&cli, container).await?;
            roll_out(&docker, container, swap, log).await?;
            log.step(ready_summary(container)).await;
        }
        DeployPlan::Database { data_dir, container } => {
            log.step(format!("Preparing data directory {data_dir}")).await;
            ensure_dir(&cli, data_dir).await?;
            // Pulled before the rollout so the old container keeps serving during the download.
            pull_image(&docker, &container.image, log).await;
            write_mount_files(&cli, container).await?;
            roll_out(&docker, container, swap, log).await?;
            log.step(ready_summary(container)).await;
        }
    }

    Ok(())
}

async fn head_commit(cli: &OsCli<'_>, dir: &str) -> Option<String> {
    let head = Clone::clone(&cli.git()).with_repository(dir).rev_parse("HEAD").await;
    head.ok().filter(|sha| !sha.is_empty())
}

/// Read after a successful `execute`. Anything that cannot be read only disables rollback.
pub(crate) async fn released(plan: &DeployPlan, executor: &CommandExecutor) -> Released {
    let cli = OsCli::new(executor);
    let mut release = Released::default();
    match plan {
        DeployPlan::App { dir, container, .. } => {
            release.image_ref = Some(container.image.clone());
            release.commit_sha = head_commit(&cli, dir).await;
        }
        // A tag can move, so the image the container actually runs is kept.
        DeployPlan::Image { container } => {
            let image = cli
                .docker()
                .containers()
                .inspect_cmd(&container.name)
                .format("{{.Image}}")
                .run()
                .await;
            release.image_ref = image
                .ok()
                .map(|out| out.stdout.trim().to_string())
                .filter(|id| !id.is_empty());
        }
        DeployPlan::Release { container } => release.image_ref = Some(container.image.clone()),
        DeployPlan::Compose(compose) => match &compose.source {
            ComposeSource::Raw { yaml } => release.compose_snapshot = Some(yaml.clone()),
            ComposeSource::Git { checkout, .. } => release.commit_sha = head_commit(&cli, checkout).await,
        },
        DeployPlan::Database { .. } => {}
    }
    release
}
