use std::time::Duration;

use laravel::model::update;
use laravel::queue::{Queueable, job};
use os::OsCli;
use os::docker::query::filter::{ContainerFilter, ContainerStatus};
use os::exec::script::IntoCommand;
use os::exec::{CommandExecutor, ExecError, ExecOutput, ExecResult};
use tokio_util::sync::CancellationToken;

use crate::actions::schedules::target_server;
use crate::events::AuditRecorded;
use crate::models::{
    InAppNotification, NotificationLevel, Schedule, ScheduleRunRecord, ScheduleScope, ScheduleStatus, Service,
    ServiceKind, User,
};
use crate::services::notifications::{self, NotificationEvent};
use crate::services::server_executor::ServerExecutor;

const MAX_OUTPUT_CHARS: usize = 4000;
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
        let finished = tokio::select! {
            finished = run_in_container(&executor, &service, target, schedule, run_id) => finished,
            () = cancelled(run_id) => {
                kill_in_container(&executor, run_id).await;
                return Ok(None);
            }
        };
        if finished.exit_code.is_none() {
            // A timeout leaves the process running inside the container.
            kill_in_container(&executor, run_id).await;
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
    let docker = OsCli::new(executor).docker();
    let label = |key: &str, value: String| ContainerFilter::Label(key.into(), value);
    let containers = docker.containers();
    let query = containers
        .ps()
        .filter(ContainerFilter::Status(ContainerStatus::Running));
    let stack = service
        .compose_type
        .as_deref()
        .is_some_and(|kind| kind.eq_ignore_ascii_case("stack"));
    let query = match service.kind {
        ServiceKind::Compose if stack => query.filter(label(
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
    let Some(container) = found.first() else {
        return Finished::failed(format!("No running container was found for {target}."));
    };

    Finished::from_exec(
        containers
            .exec(&container.id)
            .shell_kind(schedule.shell_type.into())
            .run_tracked(run_marker(run_id), &schedule.command)
            .await,
    )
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
    update!(ScheduleRunRecord::query().filter(
        ScheduleRunRecord::run_id.eq(job.run_id.as_str())
            & ScheduleRunRecord::status.is_in(ScheduleStatus::ACTIVE)
    ) {
        status: finished.status,
        exit_code: finished.exit_code,
        output: Some(output.as_str()),
        finished_at: Some(laravel::now()),
        updated_at: laravel::now(),
    })
    .await?;

    let oldest_kept = ScheduleRunRecord::query()
        .filter(ScheduleRunRecord::schedule_id.eq(job.schedule_id))
        .order_by(ScheduleRunRecord::id.desc())
        .offset(KEPT_RUNS - 1)
        .first()
        .await?;
    if let Some(oldest) = oldest_kept {
        ScheduleRunRecord::query()
            .filter(ScheduleRunRecord::schedule_id.eq(job.schedule_id) & ScheduleRunRecord::id.lt(oldest.id))
            .delete()
            .await?;
    }

    Ok(true)
}
