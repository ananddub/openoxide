use crate::os::OsCli;
use crate::utils::backup::database::destination::S3Destination;
use crate::utils::docker::core::Mount;
use crate::utils::docker::query::ServiceFilter;
use crate::utils::docker::query::filter::{ContainerFilter, ContainerStatus};
use crate::utils::docker::{DockerCli, DockerError};
use crate::utils::exec::script::IntoCommand;
use crate::utils::exec::script::sh;
use crate::utils::exec::{CommandExecutor, ExecError, ExecOutput, ExecResult, ScriptPipeline};
use crate::utils::rclone::{RcloneBuilder, RcloneCommand};
use tokio_util::sync::CancellationToken;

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

    async fn stream_to_s3(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        let rclone_target = self.destination.to_rclone_target(object_key);

        let rclone = RcloneBuilder::new(RcloneCommand::Rcat).destination(rclone_target);

        let docker = self.docker();
        let containers = docker.containers();
        let tar_run = containers
            .create("ubuntu")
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
        cli.file_api()
            .file(path.as_str())
            .rename(previous.as_str())
            .execute()
            .await?;
        if let Err(error) = cli
            .file_api()
            .file(staging.as_str())
            .rename(path.as_str())
            .execute()
            .await
        {
            cli.file_api()
                .file(previous.as_str())
                .rename(path.as_str())
                .execute()
                .await?;
            return Err(error);
        }
        Ok(out)
    }

    async fn extract(&self, object_key: &str, mount: Mount, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        let rclone_target = self.destination.to_rclone_target(object_key);

        let rclone = RcloneBuilder::new(RcloneCommand::Cat).source(rclone_target);

        let docker = self.docker();
        let containers = docker.containers();
        let tar_run = containers.create("ubuntu").interactive().rm().mount(mount).command([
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

/// `docker service ls` reports replicas as `running/desired`, optionally with a note.
fn desired_replicas(replicas: &str) -> Option<u32> {
    replicas.split_whitespace().next()?.rsplit('/').next()?.parse().ok()
}

#[cfg(test)]
#[path = "backup_test.rs"]
mod tests;
