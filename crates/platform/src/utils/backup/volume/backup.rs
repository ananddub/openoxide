use crate::os::OsCli;
use crate::utils::backup::database::destination::S3Destination;
use crate::utils::backup::retention::bounded;
use crate::utils::docker::core::Mount;
use crate::utils::docker::query::ServiceFilter;
use crate::utils::docker::query::filter::{ContainerFilter, ContainerStatus};
use crate::utils::docker::{DockerCli, DockerError};
use crate::utils::exec::script::IntoCommand;
use crate::utils::exec::script::sh;
use crate::utils::exec::{CommandExecutor, ExecError, ExecOutput, ExecResult, ScriptPipeline};
use crate::utils::rclone::{RcloneBuilder, RcloneCommand, RcloneTarget};
use tokio_util::sync::CancellationToken;

/// Where an archive waits between Docker and rclone when no shell can pipe them (the gRPC host).
/// It lies under the host's own roots, so the toolbox sees it at the same path.
// Pinned, so a new `ubuntu:latest` never changes how archives are written.
const TAR_IMAGE: &str = "ubuntu:24.04";
const STAGING_DIR: &str = "/var/lib/openoxide/backups";

#[derive(Debug, Clone)]
pub enum VolumeServiceTarget {
    SwarmService { service_name: String },
    ComposeService { project: String, service: String },
    Standalone,
}

/// What gets archived: a Docker named volume, or a host directory that is bind-mounted into containers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolumeSource {
    Volume(String),
    Directory(String),
}

impl VolumeSource {
    fn mount(&self) -> Mount {
        match self {
            Self::Volume(name) => Mount::volume(name.clone(), "/volume_data"),
            Self::Directory(path) => Mount::bind(path, "/volume_data"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct VolumeBackup {
    pub source: VolumeSource,
    pub service: VolumeServiceTarget,
    pub turn_off: bool,
}

pub struct VolumeBackupRunner<'a> {
    executor: &'a CommandExecutor,
    backup: &'a VolumeBackup,
    destination: &'a S3Destination,
}

impl<'a> VolumeBackupRunner<'a> {
    pub fn new(executor: &'a CommandExecutor, backup: &'a VolumeBackup, destination: &'a S3Destination) -> Self {
        Self {
            executor,
            backup,
            destination,
        }
    }

    fn docker(&self) -> DockerCli {
        DockerCli::from_executor(self.executor.clone())
    }

    fn docker_err(e: DockerError) -> ExecError {
        ExecError::CommandFailed {
            code: None,
            stderr: e.to_string(),
        }
    }

    async fn swarm_stop(&self, service_name: &str) -> ExecResult<u32> {
        let json = self
            .docker()
            .services()
            .list()
            .filter(ServiceFilter::Name(service_name.into()))
            .run_json()
            .await
            .map_err(Self::docker_err)?;

        let replicas = json
            .iter()
            .find(|service| service.name == service_name)
            .and_then(|service| desired_replicas(&service.replicas))
            .ok_or_else(|| ExecError::CommandFailed {
                code: Some(1),
                stderr: format!("service '{service_name}' not found or has no replicas"),
            })?;

        self.docker()
            .services()
            .scale()
            .service(service_name, 0)
            .run()
            .await
            .map_err(Self::docker_err)?;

        Ok(replicas)
    }

    async fn swarm_start(&self, service_name: &str, replicas: u32) -> ExecResult<()> {
        self.docker()
            .services()
            .scale()
            .service(service_name, replicas)
            .run()
            .await
            .map_err(Self::docker_err)?;

        Ok(())
    }

    async fn compose_stop(&self, project: &str, service: &str) -> Result<String, ExecError> {
        let containers = self
            .docker()
            .containers()
            .ps()
            .filter(ContainerFilter::Status(ContainerStatus::Running))
            .filter(ContainerFilter::Label(
                "com.docker.compose.project".into(),
                project.into(),
            ))
            .filter(ContainerFilter::Label(
                "com.docker.compose.service".into(),
                service.into(),
            ))
            .list()
            .await
            .map_err(Self::docker_err)?;

        let id = containers
            .into_iter()
            .next()
            .ok_or_else(|| ExecError::CommandFailed {
                code: Some(1),
                stderr: format!("no running container for compose project={project} service={service}"),
            })?
            .id;

        self.docker()
            .containers()
            .stop(&id)
            .run()
            .await
            .map_err(Self::docker_err)?;

        Ok(id)
    }

    async fn compose_start(&self, container_id: &str) -> ExecResult<()> {
        self.docker()
            .containers()
            .start(container_id)
            .run()
            .await
            .map_err(Self::docker_err)?;

        Ok(())
    }

    fn stages(&self) -> bool {
        matches!(self.executor, CommandExecutor::Agent(_))
    }

    /// Archives through a staged file instead of a pipe: Docker writes it, rclone uploads it, and it is
    /// removed whatever happens.
    async fn stage_to_s3(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        let (file, mount) = self.stage().await?;
        let tar = ["tar", "cf", &format!("/stage/{file}"), "-C", "/volume_data", "."];
        let result = async {
            self.docker_run(self.backup.source.mount(), mount, tar).await?;
            bounded(RcloneBuilder::new(RcloneCommand::Copyto))
                .source(RcloneTarget::Local {
                    path: format!("{STAGING_DIR}/{file}"),
                })
                .destination(self.destination.to_object_target(object_key))
                .execute_cancelled(self.executor, cancel)
                .await
                .and_then(succeeded)
        }
        .await;
        self.unstage(&file).await;
        result
    }

    async fn stage_from_s3(
        &self,
        object_key: &str,
        mount: Mount,
        cancel: &CancellationToken,
    ) -> ExecResult<ExecOutput> {
        let (file, stage) = self.stage().await?;
        let tar = ["tar", "xf", &format!("/stage/{file}"), "-C", "/volume_data"];
        let result = async {
            let download = bounded(RcloneBuilder::new(RcloneCommand::Copyto))
                .source(self.destination.to_object_target(object_key))
                .destination(RcloneTarget::Local {
                    path: format!("{STAGING_DIR}/{file}"),
                })
                .execute_cancelled(self.executor, cancel)
                .await
                .and_then(succeeded)?;
            self.docker_run(mount, stage, tar).await?;
            Ok(download)
        }
        .await;
        self.unstage(&file).await;
        result
    }

    async fn stage(&self) -> ExecResult<(String, Mount)> {
        OsCli::new(self.executor)
            .dir_api()
            .dir(STAGING_DIR)
            .create()
            .with_parents()
            .run()
            .await?;
        let file = format!("{}.tar", staged_name());
        Ok((file, Mount::bind(STAGING_DIR, "/stage")))
    }

    async fn unstage(&self, file: &str) {
        let _ = OsCli::new(self.executor)
            .file_api()
            .file(format!("{STAGING_DIR}/{file}"))
            .delete()
            .force(true)
            .run()
            .await;
    }

    async fn docker_run<const N: usize>(&self, volume: Mount, stage: Mount, command: [&str; N]) -> ExecResult<()> {
        let docker = self.docker();
        let containers = docker.containers();
        containers
            .create(TAR_IMAGE)
            .rm()
            .mount(volume)
            .mount(stage)
            .command(command)
            .run()
            .await
            .map(drop)
            .map_err(Self::docker_err)
    }

    async fn stream_to_s3(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        if self.stages() {
            return self.stage_to_s3(object_key, cancel).await;
        }
        let rclone_target = self.destination.to_object_target(object_key);

        let rclone = bounded(RcloneBuilder::new(RcloneCommand::Rcat)).destination(rclone_target);

        let docker = self.docker();
        let containers = docker.containers();
        let tar_run = containers
            .create(TAR_IMAGE)
            .rm()
            .mount(self.backup.source.mount())
            .command(["tar", "cf", "-", "-C", "/volume_data", "."]);

        let script = sh!(pipe![tar_run, rclone];);

        ScriptPipeline::new()
            .pipefail(true)
            .cmd(script)
            .execute_cancelled(self.executor, cancel)
            .await
    }

    /// A volume is extracted over. A directory is extracted beside itself and swapped in only once the
    /// whole archive arrived, because stale files would corrupt a database. The replaced directory is
    /// kept as `<path>.previous` until the next restore.
    async fn stream_from_s3(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        let VolumeSource::Directory(path) = &self.backup.source else {
            return self.extract(object_key, self.backup.source.mount(), cancel).await;
        };
        let cli = OsCli::new(self.executor);
        let staging = format!("{path}.restore");
        let previous = format!("{path}.previous");

        cli.dir_api().dir(staging.as_str()).delete().run().await?;
        cli.dir_api().dir(staging.as_str()).create().run().await?;
        let out = match self
            .extract(object_key, Mount::bind(&staging, "/volume_data"), cancel)
            .await
        {
            Ok(out) => out,
            Err(error) => {
                let _ = cli.dir_api().dir(staging.as_str()).delete().run().await;
                return Err(error);
            }
        };

        cli.dir_api().dir(previous.as_str()).delete().run().await?;
        if let Err(error) = cli
            .file_api()
            .file(path.as_str())
            .rename(previous.as_str())
            .force()
            .execute()
            .await
        {
            let _ = cli.dir_api().dir(staging.as_str()).delete().run().await;
            return Err(error);
        }
        if let Err(error) = cli
            .file_api()
            .file(staging.as_str())
            .rename(path.as_str())
            .force()
            .execute()
            .await
        {
            let _ = cli.dir_api().dir(staging.as_str()).delete().run().await;
            cli.file_api()
                .file(previous.as_str())
                .rename(path.as_str())
                .force()
                .execute()
                .await?;
            return Err(error);
        }
        Ok(out)
    }

    async fn extract(&self, object_key: &str, mount: Mount, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        if self.stages() {
            return self.stage_from_s3(object_key, mount, cancel).await;
        }
        let rclone_target = self.destination.to_object_target(object_key);

        let rclone = bounded(RcloneBuilder::new(RcloneCommand::Cat)).source(rclone_target);

        let docker = self.docker();
        let containers = docker.containers();
        let tar_run = containers.create(TAR_IMAGE).interactive().rm().mount(mount).command([
            "tar",
            "xf",
            "-",
            "-C",
            "/volume_data",
        ]);

        let script = sh!(pipe![rclone, tar_run];);

        ScriptPipeline::new()
            .pipefail(true)
            .cmd(script)
            .execute_cancelled(self.executor, cancel)
            .await
    }

    pub async fn run(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        match (&self.backup.service, self.backup.turn_off) {
            (VolumeServiceTarget::SwarmService { service_name }, true) => {
                let replicas = self.swarm_stop(service_name).await?;
                let out = self.stream_to_s3(object_key, cancel).await;
                let _ = self.swarm_start(service_name, replicas).await;
                out
            }
            (VolumeServiceTarget::SwarmService { .. }, false) => self.stream_to_s3(object_key, cancel).await,
            (VolumeServiceTarget::ComposeService { project, service }, true) => {
                let id = self.compose_stop(project, service).await?;
                let out = self.stream_to_s3(object_key, cancel).await;
                let _ = self.compose_start(&id).await;
                out
            }
            (VolumeServiceTarget::ComposeService { .. }, false) => self.stream_to_s3(object_key, cancel).await,
            (VolumeServiceTarget::Standalone, _) => self.stream_to_s3(object_key, cancel).await,
        }
    }

    pub async fn run_restore(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        match (&self.backup.service, self.backup.turn_off) {
            (VolumeServiceTarget::SwarmService { service_name }, true) => {
                let replicas = self.swarm_stop(service_name).await?;
                let out = self.stream_from_s3(object_key, cancel).await;
                let _ = self.swarm_start(service_name, replicas).await;
                out
            }
            (VolumeServiceTarget::SwarmService { .. }, false) => self.stream_from_s3(object_key, cancel).await,
            (VolumeServiceTarget::ComposeService { project, service }, true) => {
                let id = self.compose_stop(project, service).await?;
                let out = self.stream_from_s3(object_key, cancel).await;
                let _ = self.compose_start(&id).await;
                out
            }
            (VolumeServiceTarget::ComposeService { .. }, false) => self.stream_from_s3(object_key, cancel).await,
            (VolumeServiceTarget::Standalone, _) => self.stream_from_s3(object_key, cancel).await,
        }
    }
}

fn staged_name() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("volume-{nanos:x}")
}

fn succeeded(output: ExecOutput) -> ExecResult<ExecOutput> {
    if output.success() {
        return Ok(output);
    }
    Err(ExecError::CommandFailed {
        code: output.status.code(),
        stderr: output.stderr,
    })
}

/// `docker service ls` reports replicas as `running/desired`, optionally with a note.
fn desired_replicas(replicas: &str) -> Option<u32> {
    replicas.split_whitespace().next()?.rsplit('/').next()?.parse().ok()
}

#[cfg(test)]
#[path = "backup_test.rs"]
mod tests;
