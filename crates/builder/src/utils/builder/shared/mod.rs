use crate::utils::{
    builder::{
        custom_type::{DeployEvent, DeployState, IdType},
        hash_state::ApplicationState,
        repository::DockerfileCache,
        spec::BuilderEvent,
    },
    docker::DockerCli,
    exec::{CommandExecutor, ExecError, ExecResult},
    os::OsCli,
    provider::sync::BuildMessageSink,
};
use std::sync::Arc;
use tokio::{sync::mpsc, time::Duration};
use tokio_util::sync::CancellationToken;

pub mod patches;

/// Shared infrastructure for both `ApplicationBuilder` and `ComposeBuilder`.
///
/// Owns the executor, docker client, event channel, cancellation state,
/// and health-check timeout — everything that was previously duplicated
/// across the two builder structs.
#[derive(Clone, Debug)]
pub struct BuilderContext {
    pub executor: CommandExecutor,
    pub docker: DockerCli,
    events: Option<mpsc::Sender<BuilderEvent>>,
    state: Option<(Arc<ApplicationState>, IdType)>,
    pub health_timeout: Duration,
    pub dockerfile_cache: Option<Arc<dyn DockerfileCache>>,
}

/// Deploy health-wait budget. Heavy stacks (e.g. authentik) run DB migrations
/// and blueprint imports on first boot and can take minutes to report healthy,
/// so the default is generous. Override with `DEPLOY_HEALTH_TIMEOUT_SECS`.
fn default_health_timeout() -> Duration {
    let secs = std::env::var("DEPLOY_HEALTH_TIMEOUT_SECS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(300);
    Duration::from_secs(secs)
}

fn builder_event_state_opt(event: &BuilderEvent) -> Option<DeployState> {
    match event {
        BuilderEvent::Preparing => Some(DeployState::Preparing),
        BuilderEvent::SourceReady => Some(DeployState::GitSuccess),
        BuilderEvent::Building => Some(DeployState::Building),
        BuilderEvent::ImageReady => Some(DeployState::BuildSuccess),
        BuilderEvent::Deploying | BuilderEvent::Routing => Some(DeployState::Deploying),
        BuilderEvent::HealthCheck => Some(DeployState::HealthCheck),
        BuilderEvent::Deployed => Some(DeployState::Deployed),
        BuilderEvent::Cancelled => Some(DeployState::StoppedByUser),
        BuilderEvent::Failed(error) => Some(DeployState::Failed(error.clone())),
        BuilderEvent::RecoverAfterRestart => Some(DeployState::RecoverAfterRestart),
        BuilderEvent::Message(_) => None,
    }
}

impl BuildMessageSink for BuilderContext {
    fn message<'a>(&'a self, message: String) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send + 'a>> {
        Box::pin(async move {
            self.emit(BuilderEvent::Message(message)).await;
        })
    }
}

impl BuilderContext {
    pub fn new(executor: CommandExecutor) -> Self {
        Self {
            docker: DockerCli::from_executor(executor.clone()),
            executor,
            events: None,
            state: None,
            health_timeout: default_health_timeout(),
            dockerfile_cache: None,
        }
    }
    pub fn with_events(mut self, events: mpsc::Sender<BuilderEvent>) -> Self {
        self.events = Some(events);
        self
    }

    pub fn with_state(mut self, state: Arc<ApplicationState>, id: IdType) -> Self {
        self.state = Some((state, id));
        self
    }

    pub fn with_health_timeout(mut self, timeout: Duration) -> Self {
        self.health_timeout = timeout;
        self
    }

    pub fn with_dockerfile_cache(mut self, cache: Arc<dyn DockerfileCache>) -> Self {
        self.dockerfile_cache = Some(cache);
        self
    }

    // ── Cancellation ────────────────────────────────────────────────────

    pub fn cancelled(&self, token: &CancellationToken) -> ExecResult<()> {
        if token.is_cancelled() {
            Err(ExecError::StreamCancelled)
        } else {
            Ok(())
        }
    }

    // ── File I/O ────────────────────────────────────────────────────────

    pub async fn write_file_cancelled(&self, path: &str, content: &[u8], cancel: &CancellationToken) -> ExecResult<()> {
        OsCli::new(&self.executor)
            .file(path)
            .write_stdin()
            .private()
            .execute_cancelled(content, cancel)
            .await
    }

    // ── Event Emission ──────────────────────────────────────────────────

    pub async fn emit(&self, event: BuilderEvent) {
        if let Some(sender) = &self.events {
            let _ = sender.send(event.clone()).await;
        }
        if let Some((state, id)) = &self.state
            && let BuilderEvent::Message(message) = &event
            && let Some(sender) = state.get_broadcast_send(*id)
        {
            let _ = sender.send(DeployEvent::Message(message.clone()));
        }
        if let Some((state, id)) = &self.state
            && let Some(deploy_state) = builder_event_state_opt(&event)
        {
            let _ = state.send_state(*id, deploy_state);
        }
    }

    // ── Streaming command execution ─────────────────────────────────────

    /// Runs a pipeline, emitting its stdout/stderr as `Message` lines in
    /// realtime instead of one dump at the end.
    pub async fn run_pipeline_streamed(
        &self,
        pipeline: &os::exec::script::ScriptPipeline,
        cancel: &CancellationToken,
    ) -> ExecResult<()> {
        use crate::utils::exec::ExecStreamEvent;

        let (tx, mut rx) = mpsc::channel::<ExecStreamEvent>(256);

        let drain = async {
            let mut buffer: Vec<u8> = Vec::new();
            while let Some(event) = rx.recv().await {
                let bytes = match event {
                    ExecStreamEvent::Stdout(bytes) | ExecStreamEvent::Stderr(bytes) => bytes,
                };
                buffer.extend_from_slice(&bytes);
                while let Some(newline) = buffer.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = buffer.drain(..=newline).collect();
                    let text = String::from_utf8_lossy(&line);
                    let text = text.trim_end_matches(['\n', '\r']);
                    if !text.is_empty() {
                        self.emit(BuilderEvent::Message(text.to_owned())).await;
                    }
                }
            }
            // Flush a trailing partial line.
            if !buffer.is_empty() {
                let text = String::from_utf8_lossy(&buffer);
                let text = text.trim_end_matches(['\n', '\r']);
                if !text.is_empty() {
                    self.emit(BuilderEvent::Message(text.to_owned())).await;
                }
            }
        };

        let run = pipeline.execute_stream_cancelled(&self.executor, tx, cancel);
        let (status, ()) = tokio::join!(run, drain);
        // The streaming executor returns the raw exit status without failing on
        // a non-zero code, so a failed build (e.g. nixpacks "no build plan")
        // would otherwise look successful and let the deploy continue. Treat any
        // non-zero exit as an error so the pipeline stops here.
        let status = status?;
        if !status.success() {
            return Err(ExecError::CommandFailed {
                code: status.code(),
                stderr: "build command failed — see the build log above for details".into(),
            });
        }
        Ok(())
    }
}

// ── Shared Validation Helpers ───────────────────────────────────────────────

/// Validate that a name contains only safe characters (alphanumeric, `-`, `_`, `.`).
pub fn validate_name(label: &str, value: &str) -> ExecResult<()> {
    if value.is_empty()
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(ExecError::CommandFailed {
            code: None,
            stderr: format!("invalid {label} name: {value}"),
        });
    }
    Ok(())
}

/// Validate that a domain host string is safe.
pub fn validate_domain_host(host: &str) -> ExecResult<()> {
    if host.is_empty()
        || !host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '*'))
    {
        return Err(ExecError::CommandFailed {
            code: None,
            stderr: format!("invalid domain host: {host}"),
        });
    }
    Ok(())
}

pub mod mapper;
pub mod mounts;
pub mod source;
pub mod traefik;
