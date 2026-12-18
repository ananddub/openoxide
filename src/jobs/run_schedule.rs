use std::time::Duration;

use laravel::model::update;
use laravel::queue::{Queueable, job};
use os::OsCli;
use os::docker::query::filter::{ContainerFilter, ContainerStatus};
use os::exec::script::IntoCommand;
use os::exec::{CommandExecutor, ExecError, ExecOutput, ExecResult};
use tokio_util::sync::CancellationToken;

use crate::actions::schedules::{self, target_server};
use crate::events::AuditRecorded;
use crate::models::{
    InAppNotification, NotificationLevel, Project, Schedule, ScheduleRunRecord, ScheduleScope, ScheduleStatus, Server,
    Service, ServiceKind, User,
};
use crate::services::deploy::swarm::rollout::Task;
use crate::services::log_files;
use crate::services::notifications::{self, NotificationEvent};
use crate::services::server_executor::ServerExecutor;

const MAX_OUTPUT_CHARS: usize = 4000;
/// What a run's log file keeps; the schedule row itself only shows the first `MAX_OUTPUT_CHARS`.
const MAX_LOG_CHARS: usize = 200_000;
const KEPT_RUNS: u64 = 100;
const CANCEL_POLL: Duration = Duration::from_secs(1);
const KILL_AFTER: Duration = Duration::from_secs(2);

#[derive(Queueable)]
pub struct RunSchedule {
    pub schedule_id: u64,
    pub run_id: String,
}

/// How a command ended.
pub struct Finished {
    pub status: ScheduleStatus,
    pub exit_code: Option<i32>,
    pub output: String,
}

impl Finished {
    fn failed(output: impl Into<String>) -> Self {
        Self {
            status: ScheduleStatus::Failed,
            exit_code: None,
            output: output.into(),
        }
    }

    /// Combines per-node results: failed if any failed, the first non-zero exit code wins.
    pub fn merge(results: Vec<(String, Finished)>) -> Self {
        let failed = results
            .iter()
            .any(|(_, finished)| finished.status != ScheduleStatus::Succeeded);
        let exit_code = results
            .iter()
            .filter_map(|(_, finished)| finished.exit_code)
            .find(|code| *code != 0)
            .or_else(|| {
                results
                    .iter()
                    .all(|(_, finished)| finished.exit_code.is_some())
                    .then_some(0)
            });
        let output = results
            .iter()
            .map(|(node, finished)| format!("[{node}] {}", finished.output))
            .collect::<Vec<_>>()
            .join("\n");
        Self {
            status: if failed {
                ScheduleStatus::Failed
            } else {
                ScheduleStatus::Succeeded
            },
            exit_code,
            output,
        }
    }

    fn from_exec(result: ExecResult<ExecOutput>) -> Self {
        match result {
            Ok(out) => Self {
                status: if out.status.success() {
                    ScheduleStatus::Succeeded
                } else {
                    ScheduleStatus::Failed
                },
                exit_code: out.status.code(),
                output: format!("{}\n{}", out.stdout, out.stderr).trim().to_string(),
            },
            Err(ExecError::CommandFailed { code, stderr }) => Self {
                status: ScheduleStatus::Failed,
                exit_code: code,
                output: stderr.trim().to_string(),
            },
            Err(error) => Self::failed(format!("Execution error: {error}")),
        }
    }
}

#[job(timeout = 10.minutes())]
impl RunSchedule {
    pub async fn handle(self) -> laravel::Result<()> {
        let claimed = update!(Schedule::query().filter(
            Schedule::id.eq(self.schedule_id)
                & Schedule::run_id.eq(self.run_id.as_str())
                & Schedule::last_status.eq(ScheduleStatus::Queued)
        ) {
            last_status: Some(ScheduleStatus::Running),
            updated_at: laravel::now(),
        })
        .await?;
        if claimed == 0 {
            return Ok(());
        }
        update!(ScheduleRunRecord::query().filter(
            ScheduleRunRecord::run_id.eq(self.run_id.as_str())
                & ScheduleRunRecord::status.eq(ScheduleStatus::Queued)
        ) {
            status: ScheduleStatus::Running,
            started_at: Some(laravel::now()),
            updated_at: laravel::now(),
        })
        .await?;
        let schedule = Schedule::query().find_or_fail(self.schedule_id).await?;

        let Some(finished) = run(&schedule, &self.run_id).await? else {
            return Ok(());
        };
        if !record(&self, &finished).await? {
            return Ok(());
        }

        let user = User::query().find_or_fail(schedule.user_id).await?;
        let succeeded = finished.status == ScheduleStatus::Succeeded;
        AuditRecorded::emit(
            &user,
            "schedule.executed",
            "deployments",
            "schedule",
            Some(&schedule.name),
            Some(if succeeded { "succeeded" } else { "failed" }),
        )
        .await;
        if !succeeded {
            announce_failure(&schedule, &finished.output).await;
        }

        Ok(())
    }

    async fn failed(self, error: &laravel::Error) -> laravel::Result<()> {
        let finished = Finished::failed(error.to_string());
        if record(&self, &finished).await?
            && let Some(schedule) = Schedule::find(self.schedule_id).await?
        {
            announce_failure(&schedule, &finished.output).await;
        }

        Ok(())
    }
}

async fn announce_failure(schedule: &Schedule, output: &str) {
    let url = match (schedule.scope, schedule.service_id) {
        (ScheduleScope::Service, Some(id)) => format!("/services/{id}"),
        (ScheduleScope::Server, _) => "/servers".to_string(),
        _ => "/schedules".to_string(),
    };
    let title = format!("Schedule {} failed", schedule.name);
    InAppNotification::push(schedule.user_id, NotificationLevel::Error, &title, output, Some(&url)).await;
    notifications::dispatch_alert(
        schedule.user_id,
        NotificationEvent::ScheduleFailure,
        &format!("[OpenOxide] {title}"),
        output,
    )
    .await;
}

/// Resolves once the run was cancelled or removed.
async fn cancelled(run_id: &str) {
    loop {
        tokio::time::sleep(CANCEL_POLL).await;
        let run = ScheduleRunRecord::query()
            .filter(ScheduleRunRecord::run_id.eq(run_id))
            .first()
            .await;
        match run {
            Ok(Some(run)) if run.status == ScheduleStatus::Running => {}
            Ok(_) => return,
            Err(error) => tracing::warn!(run_id, %error, "could not check for cancellation"),
        }
    }
}

/// `None` once cancelled.
async fn run(schedule: &Schedule, run_id: &str) -> laravel::Result<Option<Finished>> {
    let failed = |reason: String| Ok(Some(Finished::failed(reason)));
    let Some(server) = target_server(schedule).await? else {
        return failed("The schedule has no server to run on.".to_string());
    };
    let executor = match ServerExecutor::new(&server) {
        Ok(executor) => executor.ssh_command_executor().await,
        Err(error) => Err(error),
    };
    let executor = match executor {
        Ok(executor) => executor,
        Err(error) => return failed(error),
    };

    if let (Some(target), Some(service_id)) = (&schedule.service_name, schedule.service_id) {
        let service = Service::query().find_or_fail(service_id).await?;
        // A Swarm task runs on one node, which may not be the server the schedule names.
        let swarm = service.is_stack() || (service.on_swarm() && service.kind != ServiceKind::Compose);
        let targets = if swarm {
            match swarm_task_executors(&service, target, &server, schedule.all_replicas).await {
                Ok(targets) => targets,
                Err(error) => return failed(error),
            }
        } else {
            vec![(server.name.clone(), executor)]
        };
        let all = swarm && schedule.all_replicas;
        let finished = tokio::select! {
            finished = run_on_targets(&targets, &service, target, schedule, run_id, all) => finished,
            () = cancelled(run_id) => {
                for (_, executor) in &targets {
                    kill_in_container(executor, run_id).await;
                }
                return Ok(None);
            }
        };
        if finished.exit_code.is_none() {
            // A timeout leaves the process running inside the container.
            for (_, executor) in &targets {
                kill_in_container(executor, run_id).await;
            }
        }
        return Ok(Some(finished));
    }

    let script = schedule.script.as_deref().unwrap_or(&schedule.command);
    let pid_file = format!("/tmp/openoxide-schedule-{run_id}.pid");
    let executor = match executor {
        CommandExecutor::Remote(remote) => CommandExecutor::Remote(Box::new(remote.with_job_pid_file(&pid_file))),
        other => other,
    };
    let token = CancellationToken::new();
    let finished = tokio::select! {
        result = script.execute_cancelled(&executor, &token) => Finished::from_exec(result),
        () = cancelled(run_id) => {
            kill_on_host(&executor, &pid_file).await;
            return Ok(None);
        }
    };
    if finished.exit_code.is_none() {
        kill_on_host(&executor, &pid_file).await;
    }
    Ok(Some(finished))
}

/// Hostnames of the nodes with a running task: the first one, or every distinct node when the
/// command must reach all replicas.
pub fn running_task_nodes(tasks: &[Task], all_replicas: bool) -> Vec<String> {
    let mut nodes: Vec<String> = Vec::new();
    for task in tasks
        .iter()
        .filter(|task| task.desired_state.eq_ignore_ascii_case("running") && task.current_state.starts_with("Running"))
    {
        if !nodes.contains(&task.node) {
            nodes.push(task.node.clone());
        }
        if !all_replicas {
            break;
        }
    }
    nodes
}

/// One executor per node running the service's task(s), labelled by node hostname.
async fn swarm_task_executors(
    service: &Service,
    target: &str,
    server: &Server,
    all_replicas: bool,
) -> Result<Vec<(String, CommandExecutor)>, String> {
    let control = server.control_server().await?;
    let docker = crate::services::swarm::docker(&control)?;
    let name = if service.is_stack() {
        format!("{}_{target}", service.id)
    } else {
        format!("{}_app", crate::services::deploy::swarm::stack_name(service.id as i64))
    };
    let tasks = crate::services::deploy::swarm::rollout::tasks(&docker, &name).await?;
    let nodes = running_task_nodes(&tasks, all_replicas);
    if nodes.is_empty() {
        return Err(format!("No running task of {} was found in the Swarm.", service.name));
    }
    let status = crate::services::swarm::status(&docker).await?;
    let here = crate::services::swarm::node_hostname(&docker, status.node_id.as_deref()).await;
    let owner = Project::query()
        .find_or_fail(service.project_id)
        .await
        .map_err(|error| error.to_string())?
        .user_id;
    let mut executors = Vec::with_capacity(nodes.len());
    for node in nodes {
        let target = if here.as_deref() == Some(node.as_str()) {
            control.clone()
        } else {
            crate::services::swarm::node_server(&docker, owner, &node)
                .await?
                .ok_or_else(|| format!("Add node {node} as a server to run schedules in its containers."))?
        };
        let executor = ServerExecutor::new(&target)?.ssh_command_executor().await?;
        executors.push((node, executor));
    }
    Ok(executors)
}

/// Runs on every target in turn; with several, each result is labelled by its node and the run
/// fails when any node failed.
async fn run_on_targets(
    targets: &[(String, CommandExecutor)],
    service: &Service,
    target: &str,
    schedule: &Schedule,
    run_id: &str,
    all_replicas: bool,
) -> Finished {
    let mut results = Vec::with_capacity(targets.len());
    for (node, executor) in targets {
        let finished = run_in_containers(executor, service, target, schedule, run_id, all_replicas).await;
        results.push((node.clone(), finished));
    }
    if results.len() == 1 {
        return results.remove(0).1;
    }
    Finished::merge(results)
}

/// Signals the command's whole process group on the server.
async fn kill_on_host(executor: &CommandExecutor, pid_file: &str) {
    if let CommandExecutor::Remote(remote) = executor
        && let Err(error) = remote.kill_pid_file(pid_file).await
    {
        tracing::warn!(%error, "could not stop the cancelled command");
    }
}

async fn kill_in_container(executor: &CommandExecutor, run_id: &str) {
    let processes = OsCli::new(executor).process_api();
    if let Err(error) = processes.terminate_marked(&run_marker(run_id), KILL_AFTER).await {
        // `pgrep` also fails when the command has already exited.
        tracing::debug!(%error, "no cancelled container command to stop");
    }
}

fn run_marker(run_id: &str) -> String {
    format!("openoxide-run-{run_id}")
}

/// Runs the command with `docker exec` in the targeted container. A missing container is a failed
/// run; the command never falls back to the server.
pub async fn run_in_container(
    executor: &CommandExecutor,
    service: &Service,
    target: &str,
    schedule: &Schedule,
    run_id: &str,
) -> Finished {
    run_in_containers(executor, service, target, schedule, run_id, false).await
}

/// Like [`run_in_container`]; with `all` the command runs in every matching container of the
/// node (each Swarm replica placed there) instead of the first.
pub async fn run_in_containers(
    executor: &CommandExecutor,
    service: &Service,
    target: &str,
    schedule: &Schedule,
    run_id: &str,
    all: bool,
) -> Finished {
    let docker = OsCli::new(executor).docker();
    let label = |key: &str, value: String| ContainerFilter::Label(key.into(), value);
    let containers = docker.containers();
    let query = containers
        .ps()
        .filter(ContainerFilter::Status(ContainerStatus::Running));
    let query = match service.kind {
        ServiceKind::Compose if service.is_stack() => query.filter(label(
            "com.docker.swarm.service.name",
            format!("{}_{target}", service.id),
        )),
        // Compose stacks are started with `-p {service id}`.
        ServiceKind::Compose => query
            .filter(label("com.docker.compose.project", service.id.to_string()))
            .filter(label("com.docker.compose.service", target.to_string())),
        ServiceKind::App | ServiceKind::Database => query.filter(label("openoxide.service_id", service.id.to_string())),
    };
    let found = query.list().await;
    let found = match found {
        Ok(found) => found,
        Err(error) => return Finished::failed(format!("Could not list containers: {error}")),
    };
    let chosen = if all { &found[..] } else { found.get(..1).unwrap_or(&[]) };
    if chosen.is_empty() {
        return Finished::failed(format!("No running container was found for {target}."));
    }

    let mut results = Vec::with_capacity(chosen.len());
    for container in chosen {
        let finished = Finished::from_exec(
            containers
                .exec(&container.id)
                .shell_kind(schedule.shell_type.into())
                .run_tracked(run_marker(run_id), &schedule.command)
                .await,
        );
        results.push((container.id.chars().take(12).collect::<String>(), finished));
    }
    if results.len() == 1 {
        return results.remove(0).1;
    }
    Finished::merge(results)
}

/// Records the outcome unless the run was cancelled or a newer one has taken over the schedule.
async fn record(job: &RunSchedule, finished: &Finished) -> laravel::Result<bool> {
    let output: String = finished.output.chars().take(MAX_OUTPUT_CHARS).collect();
    let recorded = update!(Schedule::query().filter(
        Schedule::id.eq(job.schedule_id)
            & Schedule::run_id.eq(job.run_id.as_str())
            & Schedule::last_status.is_in(ScheduleStatus::ACTIVE)
    ) {
        last_status: Some(finished.status),
        last_output: Some(output.as_str()),
        last_run_at: Some(laravel::now()),
        updated_at: laravel::now(),
    })
    .await?;
    if recorded == 0 {
        return Ok(false);
    }
    let active = ScheduleRunRecord::query()
        .filter(
            ScheduleRunRecord::run_id.eq(job.run_id.as_str()) & ScheduleRunRecord::status.is_in(ScheduleStatus::ACTIVE),
        )
        .get()
        .await?;
    let log: String = finished.output.chars().take(MAX_LOG_CHARS).collect();
    schedules::finish_runs(active, finished.status, finished.exit_code, &log).await?;

    let oldest_kept = ScheduleRunRecord::query()
        .filter(ScheduleRunRecord::schedule_id.eq(job.schedule_id))
        .order_by(ScheduleRunRecord::id.desc())
        .offset(KEPT_RUNS - 1)
        .first()
        .await?;
    if let Some(oldest) = oldest_kept {
        let stale = ScheduleRunRecord::query()
            .filter(ScheduleRunRecord::schedule_id.eq(job.schedule_id) & ScheduleRunRecord::id.lt(oldest.id))
            .get()
            .await?;
        log_files::delete_all(stale.iter().filter_map(|run| run.log_path.clone()).collect()).await;
        ScheduleRunRecord::query()
            .filter(ScheduleRunRecord::schedule_id.eq(job.schedule_id) & ScheduleRunRecord::id.lt(oldest.id))
            .delete()
            .await?;
    }

    Ok(true)
}
