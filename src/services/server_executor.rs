//! The one place that decides how the panel talks to a server.
//!
//! A live `host_runner` (gRPC) carries every operation unless the server is pinned to SSH; any
//! other state falls back to SSH (`oxos` + `russh`) unless the server is pinned to the agent.
//! Deployments, the proxy and the browser terminal all go through [`ServerExecutor`].

use std::sync::Arc;
use std::time::Duration;

use agent_grpc::client::Client;
use agent_grpc::v1::{
    ExecTaskOutputKind, ExecTaskRequest, FileUploadHeader, FileUploadMessage, ShellMessage, ShellOpen, ShellResize,
    file_upload_message, shell_message,
};
use agent_grpc::{MAX_CHUNK_BYTES, v1};
use async_trait::async_trait;
use laravel::context::Context;
use laravel::model::{create, update};
use os::docker::handles::containers::{ExecEvent, ExecInput};
use os::docker::{DockerApi, DockerCli, DockerSocket};
use os::exec::{
    AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecError, ExecResult, ExecStreamEvent,
};
use os::ssh::{RusshSession, RusshTerminal, execute_russh_cmd_stream};
use tokio::sync::{Mutex, OnceCell, mpsc};
use tokio_stream::wrappers::ReceiverStream;

use crate::config::timeouts::Timeouts;
use crate::models::{AgentCommand, AgentCommandStatus, Server, ServerTransport, SshKey};
use crate::services::agent::commands::CommandKind;
use crate::services::agent::session::MAX_OUTPUT_BYTES;
use crate::services::agent::{self, AgentRegistry, grpc::shell_join};
use crate::services::{local_server, log_files, ssh, ssh_agent};

const POLL_EVERY: Duration = Duration::from_millis(200);
/// How long a queued command may wait for an agent that is not connected before it is given up on,
/// so a host that dies mid-deployment fails the deployment instead of holding it for the full timeout.
const OFFLINE_GRACE: Duration = Duration::from_secs(30);
const DOCKER_SOCKET: &str = "/var/run/docker.sock";
const NO_KEY: &str = "Agent is offline and the server has no SSH key attached for fallback.";

fn deploy_command_secs() -> u32 {
    laravel::config().section::<Timeouts>().deploy_command_secs()
}

/// Which transport an operation uses for a server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Grpc,
    Ssh,
}

/// The live host wins unless the server is pinned to SSH; any other state falls back to SSH.
pub fn route_for(transport: ServerTransport, agent_live: bool) -> Result<Route, String> {
    match (transport, agent_live) {
        (ServerTransport::Ssh, _) => Ok(Route::Ssh),
        (_, true) => Ok(Route::Grpc),
        (ServerTransport::Agent, false) => Err("Agent is not connected.".to_string()),
        (ServerTransport::Auto, false) => Ok(Route::Ssh),
    }
}

pub fn route(server: &Server) -> Result<Route, String> {
    route_for(server.transport, agent::is_live(server))
}

#[derive(Debug)]
pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Output {
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// Stdout on success, otherwise the failure detail the caller can show.
    pub fn into_success(self) -> Result<String, String> {
        if self.code == 0 {
            return Ok(String::from_utf8_lossy(&self.stdout).into_owned());
        }
        let stderr = String::from_utf8_lossy(&self.stderr);
        let detail = stderr.trim();
        let detail = if detail.is_empty() {
            String::from_utf8_lossy(&self.stdout).trim().to_string()
        } else {
            detail.to_string()
        };
        Err(format!("Command exited with {}: {detail}", self.code))
    }
}

#[derive(Clone)]
pub struct ServerExecutor {
    server: Server,
    route: Route,
    session: Arc<OnceCell<RusshSession>>,
}

impl std::fmt::Debug for ServerExecutor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerExecutor")
            .field("server_id", &self.server.id)
            .field("route", &self.route)
            .finish_non_exhaustive()
    }
}

impl ServerExecutor {
    pub fn new(server: &Server) -> Result<Self, String> {
        Ok(Self {
            server: server.clone(),
            route: route(server)?,
            session: Arc::default(),
        })
    }

    pub fn route(&self) -> Route {
        self.route
    }

    /// Runs one allow-listed program and buffers its output. A non-zero exit is reported in
    /// `Output::code`; `Err` means the transport itself failed.
    pub async fn exec(&self, program: &str, args: &[&str], stdin: &[u8], timeout: Duration) -> Result<Output, String> {
        let (tx, mut rx) = mpsc::channel(64);
        let run = self.exec_stream(program, args, stdin, timeout, tx);
        let collect = async {
            let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
            while let Some(event) = rx.recv().await {
                match event {
                    ExecStreamEvent::Stdout(bytes) => stdout.extend(bytes),
                    ExecStreamEvent::Stderr(bytes) => stderr.extend(bytes),
                }
            }
            (stdout, stderr)
        };
        let (code, (stdout, stderr)) = tokio::join!(run, collect);
        Ok(Output {
            code: code?,
            stdout,
            stderr,
        })
    }

    /// Like [`exec`](Self::exec) but forwards output as it arrives; resolves to the exit code.
    pub async fn exec_stream(
        &self,
        program: &str,
        args: &[&str],
        stdin: &[u8],
        timeout: Duration,
        output: mpsc::Sender<ExecStreamEvent>,
    ) -> Result<i32, String> {
        let request = AgentCommandRequest {
            program: program.to_string(),
            args: args.iter().map(ToString::to_string).collect(),
            stdin: stdin.to_vec(),
            timeout_seconds: u32::try_from(timeout.as_secs().max(1)).unwrap_or(u32::MAX),
        };
        match self.route {
            Route::Grpc => self.grpc_exec(request, output).await.map_err(|e| e.to_string()),
            Route::Ssh => self.ssh_exec(request, output).await,
        }
    }

    /// Writes `bytes` to `destination` on the server (the host only accepts its upload roots).
    pub async fn upload(&self, destination: &str, bytes: Vec<u8>) -> Result<(), String> {
        if self.route == Route::Grpc
            && let Some(mut client) = self.grpc_client().await
        {
            return upload_over_grpc(&mut client, self.server.id, destination, bytes).await;
        }
        // No link in this process (queue worker) or SSH route: `tee` streams the bytes either way.
        let output = self
            .exec("tee", &[destination], &bytes, Duration::from_secs(120))
            .await?;
        output.into_success().map(drop)
    }

    /// Opens an interactive PTY on the host: the host's `Shell` stream when the link lives in this
    /// process, otherwise an SSH PTY.
    pub async fn shell(&self, cols: u16, rows: u16, shell: Option<&str>) -> Result<Shell, String> {
        self.shell_in(None, cols, rows, shell).await
    }

    /// Opens an interactive PTY inside `container`.
    pub async fn container_shell(
        &self,
        container: &str,
        cols: u16,
        rows: u16,
        shell: Option<&str>,
    ) -> Result<Shell, String> {
        self.shell_in(Some(container), cols, rows, shell).await
    }

    async fn shell_in(
        &self,
        container: Option<&str>,
        cols: u16,
        rows: u16,
        shell: Option<&str>,
    ) -> Result<Shell, String> {
        let shell = match shell {
            Some(name @ ("bash" | "sh" | "ash" | "zsh")) => Some(name),
            _ => None,
        };
        if self.route == Route::Grpc
            && let Some(client) = self.grpc_client().await
        {
            match open_grpc_shell(client, self.server.id, container, cols, rows, shell).await {
                Ok(open) => return Ok(open),
                Err(error) if self.server.transport == ServerTransport::Agent => return Err(error),
                Err(error) => tracing::info!(server = self.server.id, %error, "gRPC shell unavailable; using SSH"),
            }
        } else if self.server.transport == ServerTransport::Agent && self.route == Route::Grpc {
            return Err("The host link is not held by this process; retry in a moment.".into());
        }

        let session = self.ssh_session().await?;
        if let Some(name) = container {
            // No CLI fallback: a `docker exec` terminal leaves its process running on disconnect.
            return self
                .open_ssh_container_shell(name, cols, rows, shell.unwrap_or("bash"))
                .await
                .map_err(|error| {
                    format!(
                        "Cannot open a container terminal through {DOCKER_SOCKET} over SSH: {error}. \
                         The SSH user needs access to that socket and sshd must allow stream-local forwarding."
                    )
                });
        }
        let terminal = RusshTerminal::connect(session, cols, rows, shell)
            .await
            .map_err(|e| format!("Failed to start PTY shell: {e}"))?;
        Ok(Shell {
            kind: ShellKind::Ssh {
                terminal,
                _session: self.session.clone(),
            },
        })
    }

    /// The Engine API socket of an SSH server, forwarded over one SSH connection.
    pub async fn docker_api_over_ssh(&self) -> Result<DockerApi, String> {
        self.ssh_session().await?;
        Ok(DockerApi::over(DockerSocket::Ssh {
            session: self.session.clone(),
            path: DOCKER_SOCKET.into(),
        }))
    }

    /// Engine API exec over the SSH connection. Cleanup signals run over SSH too.
    async fn open_ssh_container_shell(
        &self,
        container: &str,
        cols: u16,
        rows: u16,
        shell: &str,
    ) -> Result<Shell, String> {
        let socket = DockerSocket::Ssh {
            session: self.session.clone(),
            path: DOCKER_SOCKET.into(),
        };
        let cli = DockerCli::new_local();
        let containers = cli.containers();
        let open = containers
            .socket_stream(container)
            .socket(socket)
            .cmd([shell])
            .size(cols.clamp(10, 500), rows.clamp(5, 200))
            .connect();
        let exec = tokio::time::timeout(Duration::from_secs(10), open)
            .await
            .map_err(|_| "Docker did not start the shell in time".to_string())?
            .map_err(|e| e.to_string())?;

        let mut over_ssh = self.clone();
        over_ssh.route = Route::Ssh;
        let (input, requests) = mpsc::channel(64);
        let (events, output) = mpsc::channel(64);
        tokio::spawn(exec.bridge(requests, events, over_ssh.builders(Duration::from_secs(10))));
        Ok(Shell {
            kind: ShellKind::Exec {
                input,
                output: Mutex::new(output),
                exit: std::sync::Mutex::new(None),
            },
        })
    }

    /// An `os` command executor for deployments, backed by the same route.
    pub async fn command_executor(&self) -> Result<CommandExecutor, String> {
        match self.route {
            Route::Grpc => Ok(self.transport_executor(deploy_command_secs())),
            Route::Ssh => self.ssh_command_executor().await,
        }
    }

    /// Runs typed `os` builders over the same transport as [`exec`](Self::exec). A non-zero exit
    /// is `ExecError::CommandFailed`.
    pub fn builders(&self, timeout: Duration) -> CommandExecutor {
        self.transport_executor(u32::try_from(timeout.as_secs().max(1)).unwrap_or(u32::MAX))
    }

    pub fn docker(&self, timeout: Duration) -> DockerCli {
        DockerCli::from_executor(self.builders(timeout))
    }

    fn transport_executor(&self, timeout_seconds: u32) -> CommandExecutor {
        let transport = Arc::new(PanelTransport {
            executor: self.clone(),
            context: Context::current().expect("server commands run inside the application"),
            timeout_seconds,
        });
        CommandExecutor::Agent(AgentExecutor::new(transport).with_timeout_seconds(timeout_seconds))
    }

    /// An `os` command executor over SSH, for work the gRPC host does not allow.
    pub async fn ssh_command_executor(&self) -> Result<CommandExecutor, String> {
        if self.server.transport == ServerTransport::Agent {
            return Err("This operation runs over SSH. Change the server's transport from agent-only.".into());
        }
        let (server, key) = self.ssh_credentials().await?;
        let timeout = Duration::from_secs(u64::from(deploy_command_secs()));
        Ok(match ssh::remote_executor_for(&server, &key).await? {
            CommandExecutor::Remote(remote) => CommandExecutor::Remote(Box::new(remote.with_command_timeout(timeout))),
            other => other,
        })
    }

    /// The host link, when this process is the one holding it.
    pub async fn grpc_client(&self) -> Option<Client> {
        let registry = laravel::resolve::<AgentRegistry>().await.ok()?;
        registry.grpc_client(self.server.id)
    }

    async fn ssh_credentials(&self) -> Result<(Server, SshKey), String> {
        let mut server = self.server.clone();
        local_server::repair(&mut server)
            .await
            .map_err(|e| format!("Failed to provision local SSH key: {e}"))?;
        let key_id = server.ssh_key_id.ok_or(NO_KEY)?;
        let key = SshKey::query()
            .filter(SshKey::user_id.eq(server.user_id))
            .find_or_fail(key_id)
            .await
            .map_err(|e| format!("Failed to load SSH key: {e}"))?;
        Ok((server, key))
    }

    async fn ssh_session(&self) -> Result<&RusshSession, String> {
        self.session
            .get_or_try_init(|| async {
                let (server, key) = self.ssh_credentials().await?;
                ssh_agent::connect(&server, &key).await
            })
            .await
    }

    async fn ssh_exec(
        &self,
        request: AgentCommandRequest,
        output: mpsc::Sender<ExecStreamEvent>,
    ) -> Result<i32, String> {
        let session = self.ssh_session().await?;
        let command = shell_join(&request.program, &request.args);
        let script = if self.server.needs_sudo() {
            format!("sudo -n {command}")
        } else {
            command
        };
        let timeout = Duration::from_secs(u64::from(request.timeout_seconds));
        let (code, _, _) = tokio::time::timeout(
            timeout,
            execute_russh_cmd_stream(session, &script, &request.stdin, Some(&output)),
        )
        .await
        .map_err(|_| format!("Command timed out after {}s", timeout.as_secs()))?
        .map_err(|e| format!("SSH command failed: {e}"))?;
        Ok(i32::try_from(code).unwrap_or(i32::MAX))
    }

    /// Direct `ExecTask` when this process holds the link, otherwise the mailbox row the owning
    /// web process dispatches.
    async fn grpc_exec(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        match self.grpc_client().await {
            Some(mut client) => exec_over_grpc(&mut client, request, output).await,
            None => exec_over_mailbox(self.server.id, request, output).await,
        }
    }
}

// ---- gRPC ------------------------------------------------------------------------------------

async fn exec_over_grpc(
    client: &mut Client,
    request: AgentCommandRequest,
    output: mpsc::Sender<ExecStreamEvent>,
) -> ExecResult<i32> {
    let timeout = Duration::from_secs(u64::from(request.timeout_seconds));
    let task = ExecTaskRequest {
        command: shell_join(&request.program, &request.args),
        stdin: request.stdin,
        timeout_seconds: request.timeout_seconds,
        ..Default::default()
    };
    let run = async {
        let mut stream = client
            .exec_task(task)
            .await
            .map_err(|status| ExecError::Agent(status.message().to_string()))?
            .into_inner();
        loop {
            let frame = stream
                .message()
                .await
                .map_err(|status| ExecError::Agent(status.message().to_string()))?
                .ok_or_else(|| ExecError::Agent("host_runner closed the stream early".into()))?;
            match ExecTaskOutputKind::try_from(frame.kind) {
                Ok(ExecTaskOutputKind::ExecTaskOutputStdout) => {
                    let _ = output.send(ExecStreamEvent::Stdout(frame.data)).await;
                }
                Ok(ExecTaskOutputKind::ExecTaskOutputStderr) => {
                    let _ = output.send(ExecStreamEvent::Stderr(frame.data)).await;
                }
                Ok(ExecTaskOutputKind::ExecTaskOutputExit) => return Ok(frame.exit_code),
                Ok(ExecTaskOutputKind::ExecTaskOutputError) => return Err(ExecError::Agent(frame.error)),
                _ => {}
            }
        }
    };
    tokio::time::timeout(timeout + Duration::from_secs(5), run)
        .await
        .map_err(|_| ExecError::Timeout {
            seconds: timeout.as_secs(),
        })?
}

async fn upload_over_grpc(
    client: &mut Client,
    server_id: u64,
    destination: &str,
    bytes: Vec<u8>,
) -> Result<(), String> {
    let header = FileUploadMessage {
        message: Some(file_upload_message::Message::Header(FileUploadHeader {
            server_id: i64::try_from(server_id).unwrap_or_default(),
            destination: destination.to_string(),
            total_size: bytes.len() as u64,
            checksum_sha256: String::new(),
        })),
    };
    let chunks = bytes
        .chunks(MAX_CHUNK_BYTES)
        .map(|part| FileUploadMessage {
            message: Some(file_upload_message::Message::Data(part.to_vec())),
        })
        .collect::<Vec<_>>();
    let messages = std::iter::once(header).chain(chunks);
    client
        .upload_file(futures_util::stream::iter(messages))
        .await
        .map(drop)
        .map_err(|status| format!("Upload failed: {}", status.message()))
}

/// Mailbox fallback: queue an `exec` row and poll it; output arrives as one chunk at the end.
async fn exec_over_mailbox(
    server_id: u64,
    request: AgentCommandRequest,
    output: mpsc::Sender<ExecStreamEvent>,
) -> ExecResult<i32> {
    let kind = CommandKind::Exec {
        program: request.program,
        args: request.args,
        stdin: (!request.stdin.is_empty()).then(|| String::from_utf8_lossy(&request.stdin).into_owned()),
    };
    let payload = serde_json::to_string(&kind).map_err(|e| ExecError::Agent(e.to_string()))?;
    let command = create!(AgentCommand {
        server_id: server_id,
        kind: kind.name(),
        payload: payload.as_str(),
    })
    .await
    .map_err(|e| ExecError::Agent(e.to_string()))?;

    // Dropping this future (a cancelled deployment, or the timeout below) must stop the host work...
    let mut abandoned = Context::current().map(|context| CancelOnDrop {
        command_id: command.id,
        context,
        armed: true,
    });

    let timeout = Duration::from_secs(u64::from(request.timeout_seconds.max(1)));
    let deadline = tokio::time::Instant::now() + timeout;
    let mut offline_since: Option<tokio::time::Instant> = None;
    // How much of the output has already been streamed, so each poll sends only what is new.
    let mut sent = Delivered::default();
    loop {
        let current = AgentCommand::query()
            .find_or_fail(command.id)
            .await
            .map_err(|e| ExecError::Agent(e.to_string()))?;

        if current.status.is_finished() {
            if let Some(guard) = &mut abandoned {
                guard.armed = false;
            }
            let exit = current
                .exit_code
                .unwrap_or(i32::from(current.status != AgentCommandStatus::Succeeded));
            let stored = log_files::read(current.log_path.as_deref()).await;
            let text = new_output(Some(&stored), &mut sent);
            let event = if exit == 0 {
                ExecStreamEvent::Stdout(text)
            } else {
                ExecStreamEvent::Stderr(text)
            };
            let _ = output.send(event).await;
            return Ok(exit);
        }
        let stored = log_files::read(current.log_path.as_deref()).await;
        let fresh = new_output(Some(&stored), &mut sent);
        if !fresh.is_empty() {
            let _ = output.send(ExecStreamEvent::Stdout(fresh)).await;
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(ExecError::Timeout {
                seconds: timeout.as_secs(),
            });
        }
        if current.status == AgentCommandStatus::Pending {
            let live = Server::find(server_id)
                .await
                .map_err(|e| ExecError::Agent(e.to_string()))?
                .is_some_and(|server| agent::is_live(&server));
            if live {
                offline_since = None;
            } else if offline_since.get_or_insert_with(tokio::time::Instant::now).elapsed() >= OFFLINE_GRACE {
                return Err(ExecError::Agent(format!(
                    "Agent disconnected: the command was not picked up within {}s.",
                    OFFLINE_GRACE.as_secs()
                )));
            }
        } else {
            offline_since = None;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// How much of a command's stored output has been handed on. Once the row outgrows its cap the
/// head is dropped, so a byte offset no longer says what is new; the tail last sent finds the place.
#[derive(Default)]
struct Delivered {
    len: usize,
    tail: String,
}

const TAIL_LEN: usize = 512;

/// The output not yet delivered, cut at a character boundary.
fn new_output(output: Option<&str>, sent: &mut Delivered) -> Vec<u8> {
    let output = output.unwrap_or_default();
    let mut from = if output.len() >= MAX_OUTPUT_BYTES && !sent.tail.is_empty() {
        output.rfind(sent.tail.as_str()).map_or(0, |at| at + sent.tail.len())
    } else {
        sent.len.min(output.len())
    };
    while !output.is_char_boundary(from) {
        from += 1;
    }
    sent.len = output.len();
    let mut keep = output.len().saturating_sub(TAIL_LEN);
    while !output.is_char_boundary(keep) {
        keep += 1;
    }
    sent.tail = output[keep..].to_string();
    output[from..].as_bytes().to_vec()
}

struct CancelOnDrop {
    command_id: u64,
    context: Context,
    armed: bool,
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let (context, id) = (self.context.clone(), self.command_id);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(context.scope(async move {
                if let Err(error) = cancel_command(id).await {
                    tracing::warn!(id, %error, "Could not cancel the agent command");
                }
            }));
        }
    }
}

/// An unclaimed command is dropped outright; a claimed one is left for its owner to stop.
async fn cancel_command(id: u64) -> laravel::Result<()> {
    let log_path = log_files::LogKind::AgentCommand.path(id);
    log_files::write(&log_path, "Cancelled.").await?;
    update!(AgentCommand::query().filter(AgentCommand::id.eq(id) & AgentCommand::status.eq(AgentCommandStatus::Pending)) {
        status: AgentCommandStatus::Failed,
        log_path: Some(log_path.as_str()),
        finished_at: Some(laravel::now()),
        updated_at: laravel::now(),
    })
    .await?;
    update!(AgentCommand::query().filter(
        AgentCommand::id.eq(id)
            & AgentCommand::status.is_in([AgentCommandStatus::Sent, AgentCommandStatus::Running])
    ) {
        status: AgentCommandStatus::Cancelling,
        updated_at: laravel::now(),
    })
    .await?;

    Ok(())
}

#[derive(Debug)]
struct PanelTransport {
    executor: ServerExecutor,
    context: Context,
    timeout_seconds: u32,
}

#[async_trait]
impl AgentTransport for PanelTransport {
    async fn execute(
        &self,
        mut request: AgentCommandRequest,
        output: mpsc::Sender<ExecStreamEvent>,
    ) -> ExecResult<i32> {
        // Builders stream without a deadline (`0`); the panel always has one.
        if request.timeout_seconds == 0 {
            request.timeout_seconds = self.timeout_seconds;
        }
        // The executor runs us on a bare tokio task, so re-enter the application for model access.
        self.context
            .clone()
            .scope(async {
                match self.executor.route {
                    Route::Grpc => self.executor.grpc_exec(request, output).await,
                    Route::Ssh => self.executor.ssh_exec(request, output).await.map_err(ExecError::Agent),
                }
            })
            .await
    }
}

// ---- terminal --------------------------------------------------------------------------------

/// An interactive PTY, whichever transport carries it.
pub struct Shell {
    kind: ShellKind,
}

enum ShellKind {
    Grpc {
        input: mpsc::Sender<ShellMessage>,
        output: Mutex<mpsc::Receiver<Vec<u8>>>,
        exit: Arc<std::sync::Mutex<Option<i32>>>,
    },
    /// Docker Engine exec over SSH.
    Exec {
        input: mpsc::Sender<ExecInput>,
        output: Mutex<mpsc::Receiver<ExecEvent>>,
        exit: std::sync::Mutex<Option<i32>>,
    },
    Ssh {
        terminal: RusshTerminal,
        _session: Arc<OnceCell<RusshSession>>,
    },
}

impl Shell {
    pub fn transport(&self) -> &'static str {
        match self.kind {
            ShellKind::Grpc { .. } => "grpc",
            ShellKind::Ssh { .. } | ShellKind::Exec { .. } => "ssh",
        }
    }

    /// Next chunk of PTY output; `None` once the shell has ended.
    pub async fn read_next(&self) -> Option<Vec<u8>> {
        match &self.kind {
            ShellKind::Grpc { output, .. } => output.lock().await.recv().await,
            ShellKind::Exec { output, exit, .. } => match output.lock().await.recv().await? {
                ExecEvent::Output(data) => Some(data),
                ExecEvent::Exit(code) => {
                    *exit.lock().unwrap_or_else(|e| e.into_inner()) = Some(code);
                    None
                }
            },
            ShellKind::Ssh { terminal, .. } => terminal.read_next().await,
        }
    }

    pub async fn write(&self, data: &[u8]) -> Result<(), String> {
        match &self.kind {
            ShellKind::Grpc { input, .. } => {
                send_shell(
                    input,
                    shell_message::Payload::Input(v1::ShellInput { data: data.to_vec() }),
                )
                .await
            }
            ShellKind::Exec { input, .. } => send_exec(input, ExecInput::Data(data.to_vec())).await,
            ShellKind::Ssh { terminal, .. } => terminal.write(data).await.map_err(|e| e.to_string()),
        }
    }

    pub async fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        match &self.kind {
            ShellKind::Grpc { input, .. } => {
                send_shell(
                    input,
                    shell_message::Payload::Resize(ShellResize {
                        cols: u32::from(cols.clamp(10, 500)),
                        rows: u32::from(rows.clamp(5, 200)),
                    }),
                )
                .await
            }
            ShellKind::Exec { input, .. } => {
                let (cols, rows) = (cols.clamp(10, 500), rows.clamp(5, 200));
                send_exec(input, ExecInput::Resize { cols, rows }).await
            }
            ShellKind::Ssh { terminal, .. } => terminal.resize(cols, rows).await.map_err(|e| e.to_string()),
        }
    }

    /// The shell's exit code once it has ended (not surfaced by an SSH PTY).
    pub fn exit_code(&self) -> Option<i32> {
        match &self.kind {
            ShellKind::Grpc { exit, .. } => *exit.lock().unwrap_or_else(|e| e.into_inner()),
            ShellKind::Exec { exit, .. } => *exit.lock().unwrap_or_else(|e| e.into_inner()),
            ShellKind::Ssh { .. } => None,
        }
    }
}

async fn send_shell(input: &mpsc::Sender<ShellMessage>, payload: shell_message::Payload) -> Result<(), String> {
    input
        .send(ShellMessage { payload: Some(payload) })
        .await
        .map_err(|_| "The shell has ended.".to_string())
}

async fn send_exec(input: &mpsc::Sender<ExecInput>, message: ExecInput) -> Result<(), String> {
    input
        .send(message)
        .await
        .map_err(|_| "The shell has ended.".to_string())
}

async fn open_grpc_shell(
    mut client: Client,
    server_id: u64,
    container: Option<&str>,
    cols: u16,
    rows: u16,
    shell: Option<&str>,
) -> Result<Shell, String> {
    let (input, requests) = mpsc::channel::<ShellMessage>(64);
    send_shell(
        &input,
        shell_message::Payload::Open(ShellOpen {
            server_id: i64::try_from(server_id).unwrap_or_default(),
            container: container.unwrap_or_default().to_string(),
            shell: shell.unwrap_or_default().to_string(),
            cols: u32::from(cols.clamp(10, 500)),
            rows: u32::from(rows.clamp(5, 200)),
            host: container.is_none(),
        }),
    )
    .await?;

    let mut responses = client
        .shell(ReceiverStream::new(requests))
        .await
        .map_err(|status| format!("Shell unavailable: {}", status.message()))?
        .into_inner();

    let (out_tx, out_rx) = mpsc::channel::<Vec<u8>>(64);
    let exit = Arc::new(std::sync::Mutex::new(None));
    let exit_slot = exit.clone();
    tokio::spawn(async move {
        while let Ok(Some(message)) = responses.message().await {
            match message.payload {
                Some(shell_message::Payload::Stdout(out) | shell_message::Payload::Stderr(out)) => {
                    if out_tx.send(out.data).await.is_err() {
                        return;
                    }
                }
                Some(shell_message::Payload::Exit(done)) => {
                    *exit_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(done.exit_code);
                    return;
                }
                Some(shell_message::Payload::Error(error)) => {
                    let _ = out_tx.send(format!("\r\n[{}]\r\n", error.message).into_bytes()).await;
                    return;
                }
                _ => {}
            }
        }
    });

    Ok(Shell {
        kind: ShellKind::Grpc {
            input,
            output: Mutex::new(out_rx),
            exit,
        },
    })
}

#[cfg(test)]
#[path = "server_executor_test.rs"]
mod tests;
