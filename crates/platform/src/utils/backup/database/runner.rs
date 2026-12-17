use super::{destination::S3Destination, dumper::DatabaseDumper};
use crate::os::OsCli;
use crate::utils::backup::retention::{self, bounded};
use crate::utils::docker::query::filter::{ContainerFilter, ContainerStatus};
use crate::utils::docker::{DockerCli, DockerError};
use crate::utils::exec::script::IntoCommand;
use crate::utils::exec::script::sh;
use crate::utils::exec::{CommandExecutor, ExecError, ExecOutput, ExecResult, ScriptPipeline};
use crate::utils::rclone::{RcloneBuilder, RcloneCommand, RcloneTarget};
use tokio_util::sync::CancellationToken;

/// Where a dump waits between the container and rclone when no shell can pipe them (the gRPC host):
/// one directory seen from the host and from inside the container, e.g. the bind-mounted data directory.
#[derive(Debug, Clone)]
pub struct Scratch {
    pub host_dir: String,
    pub container_dir: String,
}

pub struct BackupRunner<'a> {
    executor: &'a CommandExecutor,
    dumper: &'a DatabaseDumper,
    destination: &'a S3Destination,
    scratch: Option<Scratch>,
    compose: Option<(String, String)>,
}

impl<'a> BackupRunner<'a> {
    pub fn new(executor: &'a CommandExecutor, dumper: &'a DatabaseDumper, destination: &'a S3Destination) -> Self {
        Self {
            executor,
            dumper,
            destination,
            scratch: None,
            compose: None,
        }
    }

    pub fn staged_through(mut self, scratch: Scratch) -> Self {
        self.scratch = Some(scratch);
        self
    }

    /// Finds the container by the labels `docker compose -p <project>` puts on it, and nothing else.
    pub fn in_compose(mut self, project: impl Into<String>, service: impl Into<String>) -> Self {
        self.compose = Some((project.into(), service.into()));
        self
    }

    fn stages(&self) -> bool {
        matches!(self.executor, CommandExecutor::Agent(_))
    }

    fn docker(&self) -> DockerCli {
        DockerCli::from_executor(self.executor.clone())
    }

    /// The running container of the service: a swarm task, or a plain container found by its exact name
    /// or by the labels OpenOxide puts on the containers it creates.
    async fn resolve_container_id(&self) -> ExecResult<String> {
        let service_name = self.dumper.service_name();

        let lookups = match &self.compose {
            Some((project, service)) => vec![vec![
                ContainerFilter::Label("com.docker.compose.project".into(), project.clone()),
                ContainerFilter::Label("com.docker.compose.service".into(), service.clone()),
            ]],
            None => self
                .dumper
                .container_filters()
                .into_iter()
                .map(|filter| vec![filter])
                .collect(),
        };
        for filters in lookups {
            let docker = self.docker();
            let handle = docker.containers();
            let mut query = handle.ps().filter(ContainerFilter::Status(ContainerStatus::Running));
            for filter in filters {
                query = query.filter(filter);
            }
            let containers = query.list().await.map_err(docker_to_exec_error)?;
            if let Some(container) = containers.into_iter().next() {
                return Ok(container.id);
            }
        }

        Err(ExecError::CommandFailed {
            code: Some(1),
            stderr: format!("no running container found for service '{service_name}'"),
        })
    }

    async fn verify_connection(&self, container_id: &str) -> ExecResult<()> {
        let check_script = self.dumper.connection_check_command();

        let docker = self.docker();
        let containers = docker.containers();
        let mut exec = containers.exec(container_id).interactive();

        if let Some((key, value)) = self.dumper.secret_env() {
            exec = exec.env(key, value);
        }

        let out = exec
            .run(["sh", "-c", &check_script])
            .await
            .map_err(docker_to_exec_error)?;

        if !out.success() {
            return Err(ExecError::CommandFailed {
                code: out.status.code(),
                stderr: format!("connection check failed: {}", out.stderr),
            });
        }
        Ok(())
    }

    /// `docker exec -i <id> sh -c '<inner>' | rclone rcat <target>` written as
    /// a shell pipeline with `sh!`: the exec step and the rclone step are both
    /// typed builders rendered with full per-token quoting (Gates G2/G3), and
    /// `pipefail` makes any stage failure abort the whole stream.
    /// A failed dump can still leave a truncated object behind, which retention would count as a backup,
    /// so whatever reached the bucket under `object_key` is deleted again.
    pub async fn run(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        let result = self.dump(object_key, cancel).await;
        if result.is_err() {
            let _ = retention::delete(self.executor, self.destination, object_key).await;
        }
        result
    }

    async fn dump(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        let container_id = self.resolve_container_id().await?;

        self.verify_connection(&container_id).await?;
        if self.stages() {
            return self.stage_to_s3(&container_id, object_key, cancel).await;
        }

        let inner_cmd = self.dumper.inner_dump_command(self.executor);

        let rclone_target = self.destination.to_object_target(object_key);

        let rclone = bounded(RcloneBuilder::new(RcloneCommand::Rcat)).destination(rclone_target);

        let docker = self.docker();
        let containers = docker.containers();
        let mut exec = containers
            .exec(&container_id)
            .interactive()
            .command(["sh", "-c", &inner_cmd]);

        if let Some((key, value)) = self.dumper.secret_env() {
            exec = exec.env(key, value);
        }

        let script = sh!(pipe![exec, rclone];);

        ScriptPipeline::new()
            .pipefail(true)
            .cmd(script)
            .execute_cancelled(self.executor, cancel)
            .await
    }

    pub async fn run_restore(&self, object_key: &str, cancel: &CancellationToken) -> ExecResult<ExecOutput> {
        let container_id = self.resolve_container_id().await?;

        self.verify_connection(&container_id).await?;
        if self.stages() {
            return self.stage_from_s3(&container_id, object_key, cancel).await;
        }

        let inner_cmd = self.dumper.inner_restore_command(self.executor);

        let rclone_target = self.destination.to_object_target(object_key);

        let rclone = bounded(RcloneBuilder::new(RcloneCommand::Cat)).source(rclone_target);

        let docker = self.docker();
        let containers = docker.containers();
        let mut exec = containers
            .exec(&container_id)
            .interactive()
            .command(["sh", "-c", &inner_cmd]);

        if let Some((key, value)) = self.dumper.secret_env() {
            exec = exec.env(key, value);
        }

        let script = sh!(pipe![rclone, exec];);

        ScriptPipeline::new()
            .pipefail(true)
            .cmd(script)
            .execute_cancelled(self.executor, cancel)
            .await
    }

    fn scratch(&self) -> ExecResult<(&Scratch, String)> {
        let scratch = self.scratch.as_ref().ok_or_else(|| ExecError::CommandFailed {
            code: None,
            stderr: "this host cannot pipe a dump to rclone and has no scratch directory to stage it in".into(),
        })?;
        Ok((scratch, format!(".openoxide-dump-{}", staged_suffix())))
    }

    /// Dumps into a file the container shares with the host, uploads that file, and removes it again.
    async fn stage_to_s3(
        &self,
        container_id: &str,
        object_key: &str,
        cancel: &CancellationToken,
    ) -> ExecResult<ExecOutput> {
        let (scratch, file) = self.scratch()?;
        let inside = format!("{}/{file}", scratch.container_dir);
        // `inside` is generated here and holds no input, so it is safe in the shell redirect.
        let script = format!("{{\n{}\n}} > '{inside}'", self.dumper.inner_dump_command(self.executor));
        let result = async {
            self.exec_in(container_id, &script).await?;
            bounded(RcloneBuilder::new(RcloneCommand::Copyto))
                .source(RcloneTarget::Local {
                    path: format!("{}/{file}", scratch.host_dir),
                })
                .destination(self.destination.to_object_target(object_key))
                .execute_cancelled(self.executor, cancel)
                .await
                .and_then(succeeded)
        }
        .await;
        self.unstage(scratch, &file).await;
        result
    }

    async fn stage_from_s3(
        &self,
        container_id: &str,
        object_key: &str,
        cancel: &CancellationToken,
    ) -> ExecResult<ExecOutput> {
        let (scratch, file) = self.scratch()?;
        let inside = format!("{}/{file}", scratch.container_dir);
        let script = format!(
            "{{\n{}\n}} < '{inside}'",
            self.dumper.inner_restore_command(self.executor)
        );
        let result = async {
            bounded(RcloneBuilder::new(RcloneCommand::Copyto))
                .source(self.destination.to_object_target(object_key))
                .destination(RcloneTarget::Local {
                    path: format!("{}/{file}", scratch.host_dir),
                })
                .execute_cancelled(self.executor, cancel)
                .await
                .and_then(succeeded)?;
            self.exec_in(container_id, &script).await
        }
        .await;
        self.unstage(scratch, &file).await;
        result
    }

    async fn exec_in(&self, container_id: &str, script: &str) -> ExecResult<ExecOutput> {
        let docker = self.docker();
        let containers = docker.containers();
        let mut exec = containers.exec(container_id).interactive();
        if let Some((key, value)) = self.dumper.secret_env() {
            exec = exec.env(key, value);
        }
        let out = exec.run(["sh", "-c", script]).await.map_err(docker_to_exec_error)?;
        succeeded(out)
    }

    async fn unstage(&self, scratch: &Scratch, file: &str) {
        let _ = OsCli::new(self.executor)
            .file_api()
            .file(format!("{}/{file}", scratch.host_dir))
            .delete()
            .force(true)
            .run()
            .await;
    }
}

fn staged_suffix() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{nanos:x}")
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

fn docker_to_exec_error(e: DockerError) -> ExecError {
    ExecError::CommandFailed {
        code: None,
        stderr: e.to_string(),
    }
}
