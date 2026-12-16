//! tonic `AgentService` implementation backed by the sandbox + module store.

use crate::capabilities::exec::{self, ExecRequest, Policy};
use crate::capabilities::{docker, stats_stream};
use crate::metrics;
use crate::modules::{InstallError, LoadedModule, ModuleStore, sha256_hex};
use crate::pty::{Pty, PtyEvent};
use crate::sandbox::{Chunk, ChunkKind, RunRequest, Sandbox, Sink, TrapKind};
use agent_grpc::v1::*;
use agent_grpc::{AgentService, EXEC_ALLOWED_PROGRAMS, MAX_CHUNK_BYTES, PROTOCOL_VERSION};
use os::docker::handles::containers::{ContainerSocketExecStream, ExecEvent, ExecInput};
use os::exec::{CommandExecutor, LocalExecutor};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::{Stream, StreamExt};
use tonic::{Request, Response, Status, Streaming};

type Out<T> = Pin<Box<dyn Stream<Item = Result<T, Status>> + Send + 'static>>;

#[derive(Clone)]
pub struct HostConfig {
    pub allow_shell: bool,
    pub upload_roots: Vec<PathBuf>,
    pub max_upload_bytes: u64,
    pub instance_id: String,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            allow_shell: false,
            upload_roots: vec!["/opt/openoxide".into(), "/var/lib/openoxide".into()],
            max_upload_bytes: 256 << 20,
            instance_id: format!("{:x}", std::process::id()),
        }
    }
}

pub struct HostService {
    pub store: Arc<ModuleStore>,
    pub sandbox: Arc<Sandbox>,
    pub config: HostConfig,
    seen_commands: Mutex<VecDeque<String>>,
}

const REMEMBERED_COMMANDS: usize = 4096;

impl HostService {
    pub fn new(store: Arc<ModuleStore>, sandbox: Arc<Sandbox>, config: HostConfig) -> Self {
        Self {
            store,
            sandbox,
            config,
            seen_commands: Mutex::default(),
        }
    }

    /// Records a command id; `false` if it was already accepted.
    fn first_delivery(&self, id: &str) -> bool {
        let mut seen = self.seen_commands.lock().unwrap_or_else(|e| e.into_inner());
        if seen.iter().any(|known| known == id) {
            return false;
        }
        if seen.len() == REMEMBERED_COMMANDS {
            seen.pop_front();
        }
        seen.push_back(id.to_string());
        true
    }

    fn policy(&self) -> Policy {
        self.sandbox.config.policy.clone()
    }

    async fn run_blocking(&self, module: Arc<LoadedModule>, req: RunRequest) -> crate::sandbox::RunOutcome {
        run_in_sandbox(self.sandbox.clone(), module, req).await
    }

    async fn module_op(&self, module: &str, op: &str) -> Result<String, Status> {
        module_op(&self.store, &self.sandbox, module, op).await
    }
}

async fn run_in_sandbox(
    sandbox: Arc<Sandbox>,
    module: Arc<LoadedModule>,
    req: RunRequest,
) -> crate::sandbox::RunOutcome {
    tokio::task::spawn_blocking(move || sandbox.run(&module.module, &req))
        .await
        .expect("sandbox run never panics")
}

async fn module_op(store: &ModuleStore, sandbox: &Arc<Sandbox>, module: &str, op: &str) -> Result<String, Status> {
    let m = store
        .get(module)
        .ok_or_else(|| Status::failed_precondition(format!("module `{module}` is not loaded")))?;
    let req = RunRequest {
        op: op.into(),
        ..Default::default()
    };
    let out = run_in_sandbox(sandbox.clone(), m, req).await;
    if out.ok {
        Ok(out.output)
    } else {
        Err(Status::unavailable(format!("{module}.{op}: {}", out.error)))
    }
}

const INVOKE_QUEUE: usize = 4;
const MAX_INVOKE_PAYLOAD: usize = 4 << 20;

fn trap_kind(t: TrapKind) -> agent_grpc::v1::TrapKind {
    match t {
        TrapKind::None => agent_grpc::v1::TrapKind::TrapNone,
        TrapKind::Oom => agent_grpc::v1::TrapKind::TrapOom,
        TrapKind::Timeout => agent_grpc::v1::TrapKind::TrapTimeout,
        TrapKind::Panic => agent_grpc::v1::TrapKind::TrapPanic,
    }
}

fn to_invoke_chunk(c: Chunk, sha: &str) -> InvokeChunk {
    use InvokeChunkKind as K;
    let kind = match c.kind {
        ChunkKind::Data => K::InvokeChunkData,
        ChunkKind::Stdout => K::InvokeChunkStdout,
        ChunkKind::Stderr => K::InvokeChunkStderr,
        ChunkKind::Event => K::InvokeChunkEvent,
        ChunkKind::Result => K::InvokeChunkResult,
        ChunkKind::Error => K::InvokeChunkError,
    };
    let terminal = matches!(c.kind, ChunkKind::Result | ChunkKind::Error);
    InvokeChunk {
        kind: kind as i32,
        data: c.data,
        name: c.name,
        trap: trap_kind(c.trap) as i32,
        duration_ms: c.duration.as_millis() as u64,
        module_sha256: if terminal { sha.to_string() } else { String::new() },
    }
}

fn info(m: &LoadedModule) -> ModuleInfo {
    ModuleInfo {
        name: m.name.clone(),
        sha256: m.sha256.clone(),
        version: m.version.clone(),
        size: m.size,
    }
}

fn run_exec(
    policy: &Policy,
    program: &str,
    args: Vec<String>,
    stdin: Option<String>,
    timeout: Duration,
) -> Result<exec::ExecOutput, Status> {
    let req = ExecRequest {
        program: program.into(),
        args,
        stdin,
        timeout_ms: None,
        stream: false,
        cwd: None,
    };
    exec::run(policy, &req, timeout, 4 << 20).map_err(|e| match e {
        exec::ExecError::Denied(m) => Status::permission_denied(m),
        exec::ExecError::Timeout => Status::deadline_exceeded("timeout"),
        other => Status::unavailable(other.to_string()),
    })
}

async fn stream_stats_snapshot(
    policy: &Arc<Policy>,
    ids: &[String],
    tx: &mpsc::Sender<Result<StatsFrame, Status>>,
) -> Result<(), Status> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let list_policy = policy.clone();
    let list_tx = tx.clone();
    let include_stopped = !ids.is_empty();
    let (socket, mut containers) = tokio::task::spawn_blocking(move || {
        docker::list(&list_policy, include_stopped, deadline, &|| list_tx.is_closed())
    })
    .await
    .map_err(|e| Status::internal(e.to_string()))?
    .map_err(Status::unavailable)?;
    if include_stopped {
        containers.retain(|container| docker::selected(container, ids));
    }

    // Docker samples CPU twice per request. Limit simultaneous sockets without serializing that wait.
    let mut containers = containers.into_iter();
    let mut pending = tokio::task::JoinSet::new();
    loop {
        while pending.len() < 8 && !tx.is_closed() {
            let Some(container) = containers.next() else { break };
            let (policy, socket, tx) = (policy.clone(), socket.clone(), tx.clone());
            pending.spawn_blocking(move || docker::stats(&policy, &socket, &container, deadline, &|| tx.is_closed()));
        }
        let Some(result) = pending.join_next().await else {
            return Ok(());
        };
        let line = result
            .map_err(|e| Status::internal(e.to_string()))?
            .map_err(Status::unavailable)?;
        if let Some(line) = line {
            let frame = StatsFrame {
                json_line: format!("{line}\n"),
            };
            if tx.send(Ok(frame)).await.is_err() {
                return Ok(());
            }
        }
    }
}

fn parse_states(stdout: &[u8]) -> ContainerStatesResponse {
    let containers = String::from_utf8_lossy(stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .map(|v| {
            let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
            ContainerStatePoint {
                container_id: s("ID"),
                name: s("Names"),
                state: s("State"),
                status: s("Status"),
            }
        })
        .collect();
    ContainerStatesResponse { containers }
}

fn ack(name: &str, version: &str, sha: &str, status: ModuleStatus, detail: impl Into<String>) -> ModuleAck {
    ModuleAck {
        name: name.into(),
        version: version.into(),
        sha256: sha.into(),
        status: status as i32,
        detail: detail.into(),
    }
}

fn safe_destination(roots: &[PathBuf], dest: &str) -> Option<PathBuf> {
    let p = Path::new(dest);
    let clean = p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir));
    (clean && roots.iter().any(|r| p.starts_with(r))).then(|| p.to_path_buf())
}

/// `<crate version>+<first 12 hex of this binary's SHA-256>`: the panel matches the hash against the
/// release it published, so no hand-bumped or script-supplied label can drift from the running build.
pub fn build_version() -> &'static str {
    static VERSION: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| {
        let version = env!("CARGO_PKG_VERSION");
        match std::fs::read("/proc/self/exe") {
            Ok(bytes) => {
                let sha256 = hex::encode(<sha2::Sha256 as sha2::Digest>::digest(bytes));
                format!("{version}+{}", &sha256[..12])
            }
            Err(_) => version.to_string(),
        }
    });
    &VERSION
}

#[tonic::async_trait]
impl AgentService for HostService {
    type WatchContainerStatesStream = Out<ContainerStatesResponse>;
    type ShellStream = Out<ShellMessage>;
    type ExecTaskStream = Out<ExecTaskOutput>;
    type StreamContainerStatsStream = Out<StatsFrame>;
    type StreamServerMetricsStream = Out<ServerMetricPoint>;
    type HeartbeatStream = Out<HeartbeatResponse>;
    type InvokeStream = Out<InvokeChunk>;

    async fn get_agent_info(&self, _: Request<AgentInfoRequest>) -> Result<Response<AgentInfoResponse>, Status> {
        Ok(Response::new(AgentInfoResponse {
            protocol_version: PROTOCOL_VERSION.into(),
            agent_version: build_version().into(),
            capabilities: ["exec", "read_proc", "disk_usage", "pty", "emit_event", "log", "wasm"]
                .map(String::from)
                .into(),
            max_upload_bytes: self.config.max_upload_bytes,
            upload_roots: self
                .config
                .upload_roots
                .iter()
                .map(|p| p.display().to_string())
                .collect(),
            arch: std::env::consts::ARCH.into(),
            instance_id: self.config.instance_id.clone(),
            modules: self.store.list().iter().map(|m| info(m)).collect(),
            module_mem_limit_bytes: self.sandbox.config.max_mem,
        }))
    }

    async fn get_server_metrics(
        &self,
        _: Request<GetMetricsRequest>,
    ) -> Result<Response<ServerMetricsResponse>, Status> {
        let first = metrics::Counters::parse(&self.module_op("monitor", "collect").await?)?;
        tokio::time::sleep(Duration::from_millis(250)).await;
        let second = metrics::Counters::parse(&self.module_op("monitor", "collect").await?)?;
        let point = second.point(Some(&first));
        let host = HostInfo {
            cpu_model: std::fs::read_to_string("/proc/cpuinfo")
                .ok()
                .and_then(|t| {
                    t.lines()
                        .find(|l| l.starts_with("model name"))
                        .and_then(|l| l.split_once(':'))
                        .map(|(_, v)| v.trim().to_string())
                })
                .unwrap_or_default(),
            cpu_cores: std::thread::available_parallelism()
                .map(|n| n.get() as i32)
                .unwrap_or(1),
            os: std::env::consts::OS.into(),
            kernel: std::fs::read_to_string("/proc/sys/kernel/osrelease")
                .unwrap_or_default()
                .trim()
                .into(),
            arch: std::env::consts::ARCH.into(),
        };
        Ok(Response::new(ServerMetricsResponse {
            host: Some(host),
            metrics: vec![point],
        }))
    }

    async fn stream_server_metrics(
        &self,
        _: Request<GetMetricsRequest>,
    ) -> Result<Response<Self::StreamServerMetricsStream>, Status> {
        let (store, sandbox) = (self.store.clone(), self.sandbox.clone());
        let (tx, rx) = mpsc::channel(2);
        tokio::spawn(async move {
            // The previous counters live here, so a tick is one read instead of two 250 ms apart.
            let mut previous: Option<metrics::Counters> = None;
            let mut tick = tokio::time::interval(metrics::STREAM_EVERY);
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tick.tick().await;
                let sample = module_op(&store, &sandbox, "monitor", "collect")
                    .await
                    .and_then(|json| metrics::Counters::parse(&json));
                // The first reading only primes the counters: it has no CPU figure to report.
                let item = match sample {
                    Ok(counters) => {
                        let point = previous.is_some().then(|| counters.point(previous.as_ref()));
                        previous = Some(counters);
                        match point {
                            Some(point) => Ok(point),
                            None => continue,
                        }
                    }
                    Err(status) => Err(status),
                };
                if tx.send(item).await.is_err() {
                    break;
                }
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn get_container_states(
        &self,
        _: Request<GetMetricsRequest>,
    ) -> Result<Response<ContainerStatesResponse>, Status> {
        let policy = self.policy();
        let out = tokio::task::spawn_blocking(move || {
            run_exec(
                &policy,
                "docker",
                ["ps", "-a", "--format", "{{json .}}"].map(String::from).into(),
                None,
                Duration::from_secs(15),
            )
        })
        .await
        .map_err(|e| Status::internal(e.to_string()))??;
        Ok(Response::new(parse_states(&out.stdout)))
    }

    async fn watch_container_states(
        &self,
        _: Request<WatchRequest>,
    ) -> Result<Response<Self::WatchContainerStatesStream>, Status> {
        let (tx, rx) = mpsc::channel(4);
        let policy = self.policy();
        tokio::spawn(async move {
            let mut last: Option<Vec<u8>> = None;
            loop {
                let p = policy.clone();
                let res = tokio::task::spawn_blocking(move || {
                    run_exec(
                        &p,
                        "docker",
                        ["ps", "-a", "--format", "{{json .}}"].map(String::from).into(),
                        None,
                        Duration::from_secs(15),
                    )
                })
                .await;
                match res {
                    Ok(Ok(out)) if last.as_ref() != Some(&out.stdout) => {
                        let msg = parse_states(&out.stdout);
                        last = Some(out.stdout);
                        if tx.send(Ok(msg)).await.is_err() {
                            return;
                        }
                    }
                    Ok(Err(e)) => {
                        let _ = tx.send(Err(e)).await;
                        return;
                    }
                    _ => {}
                }
                tokio::select! { _ = tokio::time::sleep(Duration::from_secs(2)) => {}, _ = tx.closed() => return }
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn shell(&self, request: Request<Streaming<ShellMessage>>) -> Result<Response<Self::ShellStream>, Status> {
        if !self.config.allow_shell {
            return Err(Status::permission_denied("shell capability is disabled on this host"));
        }
        let mut inbound = request.into_inner();
        let open = match inbound.next().await {
            Some(Ok(ShellMessage {
                payload: Some(shell_message::Payload::Open(o)),
            })) => o,
            _ => return Err(Status::invalid_argument("first Shell message must be `open`")),
        };
        let shell = match open.shell.as_str() {
            "" => "sh",
            s @ ("sh" | "bash" | "ash" | "zsh") => s,
            other => {
                return Err(Status::permission_denied(format!(
                    "shell `{other}` is not allow-listed"
                )));
            }
        };
        let (cols, rows) = (open.cols as u16, open.rows as u16);
        if !open.container.is_empty() {
            let exec = docker::exec_shell(&self.policy(), &open.container, shell, cols, rows)
                .await
                .map_err(Status::unavailable)?;
            return Ok(Response::new(container_shell(exec, inbound)));
        }
        let resolved = ["/usr/local/bin", "/usr/bin", "/bin"]
            .iter()
            .map(|d| Path::new(d).join(shell))
            .find(|p| p.is_file());
        let Some(resolved) = resolved else {
            return Err(Status::unavailable(format!("`{shell}` not found")));
        };
        let (pty, mut events) = Pty::spawn(&resolved.to_string_lossy(), &[], cols, rows)
            .map_err(|e| Status::unavailable(format!("pty: {e}")))?;
        let pty = Arc::new(pty);
        let (tx, rx) = mpsc::channel::<Result<ShellMessage, Status>>(64);

        let out_tx = tx.clone();
        tokio::spawn(async move {
            while let Some(ev) = events.recv().await {
                let payload = match ev {
                    PtyEvent::Output(data) => shell_message::Payload::Stdout(ShellOutput { data }),
                    PtyEvent::Exit(c) => shell_message::Payload::Exit(ShellExit { exit_code: c }),
                };
                if out_tx.send(Ok(ShellMessage { payload: Some(payload) })).await.is_err() {
                    break;
                }
            }
        });
        let pty_in = pty.clone();
        tokio::spawn(async move {
            while let Some(Ok(msg)) = inbound.next().await {
                match msg.payload {
                    Some(shell_message::Payload::Input(i)) => {
                        if pty_in.write(&i.data).is_err() {
                            break;
                        }
                    }
                    Some(shell_message::Payload::Resize(r)) => {
                        let _ = pty_in.resize(r.cols as u16, r.rows as u16);
                    }
                    Some(shell_message::Payload::Close(_)) => break,
                    _ => {}
                }
            }
            // Client went away or closed: reap the shell so it cannot outlive the session.
            pty_in.kill();
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn exec_task(&self, request: Request<ExecTaskRequest>) -> Result<Response<Self::ExecTaskStream>, Status> {
        let r = request.into_inner();
        let words = split_words(&r.command).ok_or_else(|| Status::invalid_argument("unbalanced quotes in command"))?;
        let Some((program, rest)) = words.split_first() else {
            return Err(Status::invalid_argument("empty command"));
        };
        let (program, mut args) = (program.clone(), rest.to_vec());
        let (program, args) = if r.container.is_empty() {
            (program, args)
        } else {
            let mut a = vec!["exec".to_string()];
            if !r.working_directory.is_empty() {
                a.extend(["-w".into(), r.working_directory.clone()]);
            }
            if !r.stdin.is_empty() {
                a.push("-i".into());
            }
            a.push(r.container.clone());
            a.push(program);
            a.append(&mut args);
            ("docker".to_string(), a)
        };
        exec::validate(
            &self.policy(),
            &ExecRequest {
                program: program.clone(),
                args: args.clone(),
                stdin: None,
                timeout_ms: None,
                stream: false,
                cwd: None,
            },
        )
        .map_err(|e| Status::permission_denied(e.to_string()))?;
        let stdin = (!r.stdin.is_empty()).then(|| String::from_utf8_lossy(&r.stdin).into_owned());
        let timeout = Duration::from_secs(if r.timeout_seconds == 0 {
            60
        } else {
            r.timeout_seconds.min(3600)
        } as u64);
        if !r.command_id.is_empty() && !self.first_delivery(&r.command_id) {
            return Err(Status::already_exists("command was already executed"));
        }
        let policy = self.policy();
        let (tx, rx) = mpsc::channel(8);
        // The response stream closes when the panel cancels or disconnects.
        tokio::spawn(async move {
            let sink_tx = tx.clone();
            let res = tokio::task::spawn_blocking(move || {
                let req = ExecRequest {
                    program,
                    args,
                    stdin,
                    timeout_ms: None,
                    stream: true,
                    cwd: None,
                };
                let mut sink = FrameSink { tx: sink_tx };
                exec::run_streaming(&policy, &req, timeout, &mut sink)
            })
            .await;
            let frame = |kind: ExecTaskOutputKind, exit_code: i32, error: String| ExecTaskOutput {
                kind: kind as i32,
                data: vec![],
                exit_code,
                error,
            };
            use ExecTaskOutputKind as K;
            let last = match res {
                Ok(Ok(exit)) => frame(K::ExecTaskOutputExit, exit, String::new()),
                Ok(Err(e)) => frame(K::ExecTaskOutputError, -1, e.to_string()),
                Err(e) => frame(K::ExecTaskOutputError, -1, e.to_string()),
            };
            let _ = tx.send(Ok(last)).await;
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn stream_container_stats(
        &self,
        request: Request<StreamStatsRequest>,
    ) -> Result<Response<Self::StreamContainerStatsStream>, Status> {
        let r = request.into_inner();
        let policy = Arc::new(self.policy());
        let (tx, rx) = mpsc::channel(16);
        tokio::spawn(async move {
            let result = if r.stream {
                let frame = |json_line| Ok(StatsFrame { json_line });
                stats_stream::follow(policy, r.container_ids, tx.clone(), frame)
                    .await
                    .map_err(Status::unavailable)
            } else {
                stream_stats_snapshot(&policy, &r.container_ids, &tx).await
            };
            if let Err(error) = result {
                let _ = tx.send(Err(error)).await;
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }

    async fn upload_file(
        &self,
        request: Request<Streaming<FileUploadMessage>>,
    ) -> Result<Response<FileUploadResult>, Status> {
        let mut s = request.into_inner();
        let header = match s.next().await {
            Some(Ok(FileUploadMessage {
                message: Some(file_upload_message::Message::Header(h)),
            })) => h,
            _ => return Err(Status::invalid_argument("first UploadFile message must be the header")),
        };
        if header.total_size > self.config.max_upload_bytes {
            return Err(Status::resource_exhausted("file exceeds max_upload_bytes"));
        }
        let dest = safe_destination(&self.config.upload_roots, &header.destination)
            .ok_or_else(|| Status::permission_denied("destination is outside the upload roots"))?;
        let parent = dest
            .parent()
            .ok_or_else(|| Status::invalid_argument("bad destination"))?;
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;
        static UPLOADS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let tmp = parent.join(format!(
            ".upload-{}-{}.part",
            std::process::id(),
            UPLOADS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let mut file = tokio::fs::File::create(&tmp)
            .await
            .map_err(|e| Status::internal(e.to_string()))?;
        let mut hasher = <sha2::Sha256 as sha2::Digest>::new();
        let mut written = 0u64;
        let result: Result<(), Status> = async {
            while let Some(msg) = s.next().await {
                let Some(file_upload_message::Message::Data(d)) = msg?.message else {
                    return Err(Status::invalid_argument("expected data chunk"));
                };
                written += d.len() as u64;
                if written > header.total_size {
                    return Err(Status::invalid_argument("received more bytes than declared"));
                }
                sha2::Digest::update(&mut hasher, &d);
                file.write_all(&d).await.map_err(|e| Status::internal(e.to_string()))?;
            }
            if written != header.total_size {
                return Err(Status::data_loss("received fewer bytes than declared"));
            }
            let sum = hex::encode(sha2::Digest::finalize(hasher));
            if !header.checksum_sha256.is_empty() && !header.checksum_sha256.eq_ignore_ascii_case(&sum) {
                return Err(Status::data_loss("checksum mismatch"));
            }
            file.sync_all().await.map_err(|e| Status::internal(e.to_string()))?;
            tokio::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o644))
                .await
                .map_err(|e| Status::internal(e.to_string()))?;
            tokio::fs::rename(&tmp, &dest)
                .await
                .map_err(|e| Status::internal(e.to_string()))
        }
        .await;
        if let Err(e) = result {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }
        Ok(Response::new(FileUploadResult {
            bytes_written: written,
            destination: dest.display().to_string(),
        }))
    }

    async fn run_module(&self, request: Request<RunModuleRequest>) -> Result<Response<RunModuleResponse>, Status> {
        let r = request.into_inner();
        let m = self
            .store
            .get(&r.module)
            .ok_or_else(|| Status::not_found(format!("module `{}` is not loaded", r.module)))?;
        let sha = m.sha256.clone();
        let out = self
            .run_blocking(
                m,
                RunRequest {
                    op: r.op,
                    args_json: r.args_json,
                    timeout_ms: r.timeout_ms,
                    mem_limit_bytes: r.mem_limit_bytes,
                },
            )
            .await;
        let trap = match out.trap {
            TrapKind::None => agent_grpc::v1::TrapKind::TrapNone,
            TrapKind::Oom => agent_grpc::v1::TrapKind::TrapOom,
            TrapKind::Timeout => agent_grpc::v1::TrapKind::TrapTimeout,
            TrapKind::Panic => agent_grpc::v1::TrapKind::TrapPanic,
        };
        Ok(Response::new(RunModuleResponse {
            ok: out.ok,
            output: out.output,
            error: out.error,
            trap: trap as i32,
            duration_ms: out.duration.as_millis() as u64,
            module_sha256: sha,
        }))
    }

    async fn push_module(&self, request: Request<Streaming<ModuleChunk>>) -> Result<Response<ModuleAck>, Status> {
        let mut s = request.into_inner();
        let Some(first) = s.next().await.transpose()? else {
            return Err(Status::invalid_argument("empty stream"));
        };
        let (name, version, sha, total) = (
            first.name.clone(),
            first.version.clone(),
            first.sha256.clone(),
            first.total_size,
        );
        let reject = |detail: &str| {
            Ok(Response::new(ack(
                &name,
                &version,
                &sha,
                ModuleStatus::Rejected,
                detail,
            )))
        };
        if total as usize > crate::modules::MAX_MODULE_BYTES {
            return reject("module too large");
        }
        let mut bytes = Vec::with_capacity(total as usize);
        let mut chunk = Some(first);
        while let Some(c) = chunk.take() {
            if c.data.len() > MAX_CHUNK_BYTES {
                return reject("chunk exceeds 64 KiB");
            }
            bytes.extend_from_slice(&c.data);
            if bytes.len() as u64 > total {
                return reject("received more bytes than declared");
            }
            chunk = s.next().await.transpose()?;
        }
        if bytes.len() as u64 != total {
            return reject("received fewer bytes than declared");
        }
        let store = self.store.clone();
        let (n, v, h) = (name.clone(), version.clone(), sha.clone());
        // Compilation happens off the async threads so heartbeats keep flowing.
        let res = tokio::task::spawn_blocking(move || store.install(&n, &v, &bytes, &h))
            .await
            .map_err(|e| Status::internal(e.to_string()))?;
        Ok(Response::new(match res {
            Ok(m) => ack(&name, &version, &m.sha256, ModuleStatus::Loaded, "active"),
            Err(e @ (InstallError::ShaMismatch { .. } | InstallError::Invalid(_))) => {
                ack(&name, &version, &sha, ModuleStatus::VerifyFailed, e.to_string())
            }
            Err(e) => ack(&name, &version, &sha, ModuleStatus::Rejected, e.to_string()),
        }))
    }

    async fn rollback_module(&self, request: Request<RollbackModuleRequest>) -> Result<Response<ModuleAck>, Status> {
        let name = request.into_inner().name;
        let store = self.store.clone();
        let n = name.clone();
        let res = tokio::task::spawn_blocking(move || store.rollback(&n))
            .await
            .map_err(|e| Status::internal(e.to_string()))?;
        Ok(Response::new(match res {
            Ok(m) => ack(
                &name,
                &m.version,
                &m.sha256,
                ModuleStatus::RolledBack,
                "restored previous version",
            ),
            Err(e) => ack(&name, "", "", ModuleStatus::Rejected, e.to_string()),
        }))
    }

    async fn module_sync(&self, request: Request<ModuleSyncRequest>) -> Result<Response<ModuleSyncResponse>, Status> {
        let loaded = self.store.list();
        let needed = request
            .into_inner()
            .desired
            .into_iter()
            .filter(|d| {
                !loaded
                    .iter()
                    .any(|m| m.name == d.name && m.sha256.eq_ignore_ascii_case(&d.sha256))
            })
            .collect();
        Ok(Response::new(ModuleSyncResponse {
            needed,
            loaded: loaded.iter().map(|m| info(m)).collect(),
        }))
    }

    async fn invoke(&self, request: Request<InvokeRequest>) -> Result<Response<Self::InvokeStream>, Status> {
        let r = request.into_inner();
        if r.action.is_empty() || r.action.len() > 128 || r.payload.len() > MAX_INVOKE_PAYLOAD {
            return Err(Status::invalid_argument("empty/oversized action or payload"));
        }
        let module = self
            .store
            .get(&r.module)
            .ok_or_else(|| Status::not_found(format!("module `{}` is not loaded", r.module)))?;
        let sha = module.sha256.clone();
        let sandbox = self.sandbox.clone();
        // Small on purpose: a slow consumer stalls the guest instead of buffering its output.
        let (tx, rx) = mpsc::channel::<Chunk>(INVOKE_QUEUE);
        let out_tx = tx.clone();
        let req = RunRequest {
            op: r.action,
            args_json: String::from_utf8_lossy(&r.payload).into_owned(),
            timeout_ms: r.timeout_ms,
            mem_limit_bytes: r.mem_limit_bytes,
        };
        tokio::task::spawn_blocking(move || {
            let outcome = sandbox.run_stream(&module.module, &req, Sink::new(tx));
            // Dropped consumer: nobody is left to read the verdict.
            let _ = out_tx.blocking_send(Chunk::terminal(&outcome));
        });
        let stream = ReceiverStream::new(rx).map(move |c| Ok(to_invoke_chunk(c, &sha)));
        Ok(Response::new(Box::pin(stream)))
    }

    async fn heartbeat(
        &self,
        request: Request<Streaming<HeartbeatRequest>>,
    ) -> Result<Response<Self::HeartbeatStream>, Status> {
        let mut inbound = request.into_inner();
        let (tx, rx) = mpsc::channel(16);
        let (store, instance) = (self.store.clone(), self.config.instance_id.clone());
        tokio::spawn(async move {
            while let Some(Ok(hb)) = inbound.next().await {
                let resp = HeartbeatResponse {
                    seq: hb.seq,
                    timestamp: std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0),
                    instance_id: instance.clone(),
                    modules: store.list().iter().map(|m| info(m)).collect(),
                };
                if tx.send(Ok(resp)).await.is_err() {
                    break;
                }
            }
        });
        Ok(Response::new(Box::pin(ReceiverStream::new(rx))))
    }
}

/// Carries a `Shell` stream over a Docker exec; the process is stopped when the client goes away.
fn container_shell(exec: ContainerSocketExecStream, mut inbound: Streaming<ShellMessage>) -> Out<ShellMessage> {
    let (input, requests) = mpsc::channel(64);
    let (events, mut outputs) = mpsc::channel(64);
    let (tx, rx) = mpsc::channel::<Result<ShellMessage, Status>>(64);

    tokio::spawn(exec.bridge(requests, events, CommandExecutor::Local(LocalExecutor::new())));
    tokio::spawn(async move {
        loop {
            let event = tokio::select! {
                event = outputs.recv() => event,
                () = tx.closed() => None,
            };
            let payload = match event {
                Some(ExecEvent::Output(data)) => shell_message::Payload::Stdout(ShellOutput { data }),
                Some(ExecEvent::Exit(exit_code)) => shell_message::Payload::Exit(ShellExit { exit_code }),
                None => break,
            };
            if tx.send(Ok(ShellMessage { payload: Some(payload) })).await.is_err() {
                break;
            }
        }
    });
    tokio::spawn(async move {
        loop {
            // Once the exec has ended there is nothing left to feed.
            let message = tokio::select! {
                message = inbound.next() => message,
                () = input.closed() => break,
            };
            let Some(Ok(message)) = message else { break };
            let next = match message.payload {
                Some(shell_message::Payload::Input(i)) => ExecInput::Data(i.data),
                Some(shell_message::Payload::Resize(r)) => ExecInput::Resize {
                    cols: r.cols as u16,
                    rows: r.rows as u16,
                },
                Some(shell_message::Payload::Close(_)) => break,
                _ => continue,
            };
            if input.send(next).await.is_err() {
                break;
            }
        }
    });
    Box::pin(ReceiverStream::new(rx))
}

/// Minimal shell-word splitting (single/double quotes, backslash); never invokes a shell.
fn split_words(s: &str) -> Option<Vec<String>> {
    let (mut words, mut cur, mut in_word) = (vec![], String::new(), false);
    let mut chars = s.chars();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some('"'), '\\') => cur.push(chars.next()?),
            (Some(_), c) => cur.push(c),
            (None, '\'' | '"') => {
                quote = Some(c);
                in_word = true
            }
            (None, '\\') => {
                cur.push(chars.next()?);
                in_word = true
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false
                }
            }
            (None, c) => {
                cur.push(c);
                in_word = true
            }
        }
    }
    if quote.is_some() {
        return None;
    }
    if in_word {
        words.push(cur)
    }
    Some(words)
}

pub fn sha_of(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

pub const ALLOWED: [&str; 17] = EXEC_ALLOWED_PROGRAMS;

/// Forwards output frames to the panel as the process writes them; a closed response stream
/// (panel cancelled or disconnected) cancels the command.
struct FrameSink {
    tx: mpsc::Sender<Result<ExecTaskOutput, Status>>,
}

impl exec::Sink for FrameSink {
    fn chunk(&mut self, pipe: exec::Pipe, data: &[u8]) -> bool {
        let kind = match pipe {
            exec::Pipe::Stdout => ExecTaskOutputKind::ExecTaskOutputStdout,
            exec::Pipe::Stderr => ExecTaskOutputKind::ExecTaskOutputStderr,
        };
        let frame = ExecTaskOutput {
            kind: kind as i32,
            data: data.to_vec(),
            exit_code: 0,
            error: String::new(),
        };
        self.tx.blocking_send(Ok(frame)).is_ok()
    }

    fn cancelled(&self) -> bool {
        self.tx.is_closed()
    }
}
