//! gRPC transport to `host_runner`: the panel is the client, whether it dials a reachable host
//! or accepts the tunnel a host behind NAT dials out to us.
//!
//! The `agent_commands` table stays the mailbox between processes: jobs, the scheduler and
//! queue workers insert rows; whichever web process owns the live link dispatches them. Link
//! health feeds the same `servers` columns the SSH fallback consults (`agent::is_live`), so a
//! dead `host_runner` silently routes deploys, proxy work and terminals back over SSH (`ServerExecutor`).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agent_grpc::client::{Client, Incoming, connect_direct, connect_direct_mtls, read_hello};
use agent_grpc::tls::TunnelAcceptor;
use agent_grpc::v1::{
    AgentInfoRequest, ExecTaskOutputKind, ExecTaskRequest, GetMetricsRequest, HeartbeatRequest, InvokeChunkKind,
    InvokeRequest, ModuleChunk, ModuleInfo, ModuleSyncRequest, StreamStatsRequest,
};
use agent_grpc::{MAX_CHUNK_BYTES, v1::ModuleStatus};

use laravel::context::Context;
use laravel::storage;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;
use tokio::time::{MissedTickBehavior, interval, timeout};

use super::commands::CommandKind;
use super::mtls;
use super::registry::{AgentRegistry, GrpcConn};
use super::session::{Connection, Session};
use super::types::{ContainerStat, Metrics, parse_size};
use crate::config::agent::Agent;
use crate::config::timeouts::Timeouts;
use crate::models::{AgentCommand, AgentCommandStatus, AgentModule, AgentStatus, Server};
use crate::services::containers;

pub const KIND_INVOKE: &str = "invoke";
pub const KIND_MODULE_PUSH: &str = "module_push";
pub const KIND_MODULE_ROLLBACK: &str = "module_rollback";

const HEARTBEAT_EVERY: Duration = Duration::from_secs(10);
const METRICS_EVERY: Duration = Duration::from_secs(15);
const OUTPUT_FLUSH_EVERY: Duration = Duration::from_millis(250);
const OUTPUT_FLUSH_BYTES: usize = 4096;
const RPC_TIMEOUT: Duration = Duration::from_secs(20);
/// How often the metrics stream asks Reverb whether anyone is still watching.
const VIEWER_CHECK_EVERY: Duration = Duration::from_secs(3);
/// The host sends a point every second; a stream this quiet is closed and reopened.
const METRICS_QUIET_LIMIT: Duration = Duration::from_secs(10);
const METRICS_RETRY_PAUSE: Duration = Duration::from_secs(5);

/// `agent_commands.payload` for `invoke`.
#[derive(Serialize, Deserialize)]
pub struct InvokePayload {
    pub module: String,
    pub action: String,
    #[serde(default)]
    pub payload: String,
    #[serde(default)]
    pub timeout_ms: u32,
}

/// `agent_commands.payload` for `module_push`.
#[derive(Serialize, Deserialize)]
pub struct ModulePushPayload {
    pub module_id: u64,
}

/// `agent_commands.payload` for `module_rollback`.
#[derive(Serialize, Deserialize)]
pub struct ModuleRollbackPayload {
    pub name: String,
}

// ---- connecting ------------------------------------------------------------------------------

static TUNNEL_STARTED: AtomicBool = AtomicBool::new(false);

/// Server-process tick: starts the tunnel listener once and (re)dials every directly reachable host
/// that is not connected to this process.
pub async fn maintain() -> laravel::Result<()> {
    let listen = laravel::config().section::<Agent>().tunnel_listen.clone();
    if let Some(addr) = listen.filter(|a| !a.trim().is_empty())
        && !TUNNEL_STARTED.swap(true, Ordering::SeqCst)
    {
        let acceptor = match mtls::tunnel_acceptor() {
            Ok(acceptor) => acceptor,
            Err(error) => {
                // Never fall back to a plaintext listener when mTLS is required.
                TUNNEL_STARTED.store(false, Ordering::SeqCst);
                tracing::error!(%error, "Could not load the agent CA; tunnel listener not started");
                return dial_direct_hosts().await;
            }
        };
        match TcpListener::bind(addr.trim()).await {
            Ok(listener) => {
                tracing::info!(%addr, mtls = acceptor.is_some(), "Agent tunnel listener ready");
                let context = Context::current().expect("ticks run inside the application");
                tokio::spawn(context.scope(serve_tunnels_with(listener, acceptor)));
            }
            Err(error) => {
                TUNNEL_STARTED.store(false, Ordering::SeqCst);
                tracing::error!(%error, %addr, "Could not bind the agent tunnel listener");
            }
        }
    }
    dial_direct_hosts().await
}

/// Plaintext tunnel listener (mTLS disabled, or tests).
pub async fn serve_tunnels(listener: TcpListener) {
    serve_tunnels_with(listener, None).await
}

/// Accepts dial-out connections until the listener fails. Each tunnel runs in its own task. With an
/// `acceptor`, a host must complete mutual TLS before it may even send its hello line, and the
/// certificate it proved must belong to the server its token names.
pub async fn serve_tunnels_with(listener: TcpListener, acceptor: Option<TunnelAcceptor>) {
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            return;
        };
        let acceptor = acceptor.clone();
        let context = Context::current().expect("listener runs inside the application");
        tokio::spawn(context.scope(async move {
            let hello = match &acceptor {
                None => read_hello(stream).await,
                Some(acceptor) => match acceptor.accept(stream).await {
                    Ok((tls, names)) => read_hello(tls).await.map(|mut hello| {
                        hello.peer_names = names;
                        hello
                    }),
                    Err(error) => {
                        return tracing::warn!(%peer, %error, "Tunnel TLS handshake failed (missing, untrusted or expired client certificate?)");
                    }
                },
            };
            match hello {
                Ok(hello) => accept_tunnel(hello, acceptor.is_some()).await,
                Err(error) => tracing::warn!(%peer, %error, "Rejected malformed or timed-out tunnel hello"),
            }
        }));
    }
}

async fn accept_tunnel(hello: Incoming, require_identity: bool) {
    let Some(server) = super::authenticate_token(&hello.token).await else {
        hello.reject("unauthorized").await;
        return;
    };
    if require_identity && !mtls::peer_matches(server.id, &hello.peer_names) {
        tracing::warn!(
            server = server.id,
            "Tunnel certificate does not belong to the authenticated server"
        );
        hello.reject("certificate mismatch").await;
        return;
    }
    let instance = hello.instance_id.clone();
    match hello.accept().await {
        Ok(client) => run_session(server, client, instance).await,
        Err(error) => tracing::warn!(%error, "Tunnel handshake failed"),
    }
}

/// Dials servers that have a `grpc_endpoint` and no live session in this process.
async fn dial_direct_hosts() -> laravel::Result<()> {
    let registry = laravel::resolve::<AgentRegistry>().await?;
    let servers = Server::query()
        .filter(Server::grpc_endpoint.is_not_null())
        .get()
        .await?;

    for server in servers {
        let Some(endpoint) = server.grpc_endpoint.clone().filter(|e| !e.trim().is_empty()) else {
            continue;
        };
        if registry.is_connected(server.id) || !should_dial(&server) {
            continue;
        }
        let Some(token) = super::bearer_token(&server) else {
            continue;
        };
        let context = Context::current().expect("ticks run inside the application");
        tokio::spawn(context.scope(async move {
            let attempt = timeout(Duration::from_secs(15), dial(&endpoint, &token)).await;
            match attempt {
                Ok(Ok(client)) => run_session(server, client, format!("direct-{endpoint}")).await,
                Ok(Err(error)) => tracing::debug!(%error, %endpoint, "Direct dial failed; SSH remains the fallback"),
                Err(_) => tracing::debug!(%endpoint, "Direct dial timed out; SSH remains the fallback"),
            }
        }));
    }
    Ok(())
}

/// `https://` endpoints use mutual TLS when enabled; `http://` stays plaintext as the operator configured it.
async fn dial(endpoint: &str, token: &str) -> Result<Client, String> {
    if endpoint.starts_with("https://")
        && let Some(client_mtls) = mtls::client_mtls()?
    {
        return connect_direct_mtls(endpoint, Some(token), &client_mtls)
            .await
            .map_err(|e| e.to_string());
    }
    connect_direct(endpoint, Some(token)).await.map_err(|e| e.to_string())
}

/// Servers pinned to SSH are left alone.
fn should_dial(server: &Server) -> bool {
    server.transport != crate::models::ServerTransport::Ssh
}

// ---- the session -----------------------------------------------------------------------------

enum Event {
    Output(u64, String),
    Done(u64, i32, Option<String>),
    Beat,
    Metrics(Result<Metrics, String>),
    Stats(Vec<ContainerStat>),
    Lost(String),
}

/// Runs one link until it drops, a newer link replaces it, or heartbeats fail.
pub async fn run_session(server: Server, mut client: Client, instance_hint: String) {
    let Ok(registry) = laravel::resolve::<AgentRegistry>().await else {
        return;
    };
    let info = match timeout(
        RPC_TIMEOUT,
        client.get_agent_info(AgentInfoRequest {
            server_id: server.id as i64,
        }),
    )
    .await
    {
        Ok(Ok(info)) => info.into_inner(),
        Ok(Err(error)) => return tracing::warn!(%error, server = server.id, "host_runner did not answer GetAgentInfo"),
        Err(_) => return tracing::warn!(server = server.id, "host_runner timed out on GetAgentInfo"),
    };
    let instance_id = if info.instance_id.is_empty() {
        instance_hint
    } else {
        info.instance_id.clone()
    };

    let (replaced_tx, mut replaced) = oneshot::channel();
    let link = registry.register_grpc(
        server.id,
        GrpcConn {
            client: client.clone(),
            replaced: replaced_tx,
        },
    );

    let connection = Connection {
        version: info.agent_version.clone(),
        arch: info.arch.clone(),
        instance_id,
        link,
    };
    let mut session = Session::new(server, connection, registry);
    if let Err(error) = session.mark_connected().await {
        tracing::warn!(%error, "Could not record host_runner connection");
    }

    let (events_tx, mut events) = mpsc::channel::<Event>(64);
    spawn_heartbeat(client.clone(), events_tx.clone());
    // Their own tasks: a half-polled future here could hold a database connection that another
    // branch of the session loop is waiting for.
    let context = Context::current().expect("sessions run inside the application");
    let (sync_client, server_id) = (client.clone(), session.server_id());
    let mut module_sync = tokio::spawn(context.scope(async move {
        sync_modules(&sync_client, server_id).await;
    }));
    let mut syncing_modules = true;

    let live_containers =
        Context::current().map(|context| tokio::spawn(context.scope(containers::publish(session.server().clone()))));

    // While someone watches, the host streams a point every second and the poll below only
    // feeds the container count.
    let streaming = Arc::new(AtomicBool::new(false));
    let live_metrics = Context::current().map(|context| {
        let task = follow_metrics(
            client.clone(),
            session.server_id(),
            streaming.clone(),
            events_tx.clone(),
        );
        tokio::spawn(context.scope(task))
    });

    let (mut metrics_busy, mut metrics_due) = (false, Instant::now() - METRICS_EVERY);
    let mut running_containers = 0u32;
    let mut tick = interval(Duration::from_secs(1));
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut output_tick = interval(OUTPUT_FLUSH_EVERY);
    output_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            Some(event) = events.recv() => match event {
                Event::Output(id, text) => {
                    let pending = session.output.entry(id).or_default();
                    pending.push_str(&text);
                    if pending.len() >= OUTPUT_FLUSH_BYTES {
                        session.flush_output().await;
                    }
                }
                Event::Done(id, exit, error) => session.finish_command(id, exit, error).await,
                Event::Beat => {
                    session.touch_heartbeat().await;
                    session.renew_leases().await;
                }
                Event::Metrics(result) => {
                    metrics_busy = false;
                    match result {
                        Ok(mut metrics) => {
                            metrics.containers_running = running_containers;
                            session.heartbeat(metrics).await;
                        }
                        Err(error) => tracing::warn!(server_id = session.server_id(), %error, "Could not collect host metrics"),
                    }
                }
                Event::Stats(containers) => {
                    running_containers = u32::try_from(containers.len()).unwrap_or(u32::MAX);
                    session.record_service_stats(&containers).await;
                }
                Event::Lost(reason) => {
                    tracing::info!(server = session.server_id(), %reason, "host_runner link lost");
                    break;
                }
            },
            _ = &mut replaced => break,
            _ = &mut module_sync, if syncing_modules => syncing_modules = false,
            _ = output_tick.tick() => session.flush_output().await,
            _ = tick.tick() => {
                if !syncing_modules && !metrics_busy && metrics_due.elapsed() >= METRICS_EVERY {
                    metrics_due = Instant::now();
                    metrics_busy = !streaming.load(Ordering::Relaxed);
                    spawn_collectors(client.clone(), events_tx.clone(), metrics_busy);
                }
                session.stop_cancelled().await;
                dispatch_pending(&mut session, &client, &events_tx).await;
            }
        }
    }
    if let Some(sampler) = live_containers {
        sampler.abort();
    }
    if let Some(stream) = live_metrics {
        stream.abort();
    }
    module_sync.abort();
    session.finish().await;
}

fn spawn_heartbeat(mut client: Client, events: mpsc::Sender<Event>) {
    tokio::spawn(async move {
        let (tx, mut rx) = mpsc::channel::<HeartbeatRequest>(1);
        let requests = futures_util::stream::poll_fn(move |cx| rx.poll_recv(cx));
        let mut responses = match client.heartbeat(requests).await {
            Ok(r) => r.into_inner(),
            Err(error) => return drop(events.send(Event::Lost(format!("heartbeat: {error}"))).await),
        };
        // Replies are consumed continuously so a closed link is noticed at once; a silently dead
        // peer is caught by the channel's HTTP/2 keep-alive and surfaces here the same way.
        let reader = async {
            while let Ok(Some(_)) = responses.message().await {
                if events.send(Event::Beat).await.is_err() {
                    return;
                }
            }
        };
        let writer = async {
            for seq in 1u64.. {
                if tx.send(HeartbeatRequest { seq }).await.is_err() {
                    break;
                }
                tokio::time::sleep(HEARTBEAT_EVERY).await;
            }
        };
        tokio::select! { _ = reader => {}, _ = writer => {} }
        let _ = events.send(Event::Lost("heartbeat stream closed".into())).await;
    });
}

/// Host metrics and per-container usage, collected off the session loop so a slow Docker
/// never delays command dispatch.
fn spawn_collectors(client: Client, events: mpsc::Sender<Event>, with_metrics: bool) {
    if with_metrics {
        let mut metrics_client = client.clone();
        let metrics_events = events.clone();
        tokio::spawn(async move {
            let call = metrics_client.get_server_metrics(GetMetricsRequest::default());
            let result = match timeout(RPC_TIMEOUT, call).await {
                Ok(Ok(response)) => response
                    .into_inner()
                    .metrics
                    .last()
                    .map(metrics_from_point)
                    .ok_or_else(|| "GetServerMetrics returned no samples".into()),
                Ok(Err(error)) => Err(format!("GetServerMetrics: {error}")),
                Err(_) => Err("GetServerMetrics timed out".into()),
            };
            let _ = metrics_events.send(Event::Metrics(result)).await;
        });
    }
    tokio::spawn(async move {
        if let Some(containers) = collect_stats(client).await {
            let _ = events.send(Event::Stats(containers)).await;
        }
    });
}

/// Opens `StreamServerMetrics` while a page is subscribed to the server's channel and forwards
/// each point to the session. `streaming` tells the session the background poll can rest.
async fn follow_metrics(mut client: Client, server_id: u64, streaming: Arc<AtomicBool>, events: mpsc::Sender<Event>) {
    loop {
        if !containers::has_viewers(server_id).await {
            tokio::time::sleep(Duration::from_secs(2)).await;
            continue;
        }
        streaming.store(true, Ordering::Relaxed);
        let ended = stream_metrics(&mut client, server_id, &events).await;
        streaming.store(false, Ordering::Relaxed);
        if let Err(error) = ended {
            tracing::debug!(server_id, %error, "Metrics stream stopped");
            tokio::time::sleep(METRICS_RETRY_PAUSE).await;
        }
    }
}

/// `Ok` once the last viewer leaves; dropping the stream tells the host to stop sampling.
async fn stream_metrics(client: &mut Client, server_id: u64, events: &mpsc::Sender<Event>) -> Result<(), String> {
    let response = client.stream_server_metrics(GetMetricsRequest::default()).await;
    let mut points = response.map_err(|status| status.message().to_string())?.into_inner();
    let mut check = interval(VIEWER_CHECK_EVERY);
    check.set_missed_tick_behavior(MissedTickBehavior::Delay);
    check.tick().await;
    loop {
        tokio::select! {
            point = timeout(METRICS_QUIET_LIMIT, points.message()) => {
                let point = point
                    .map_err(|_| "the host stopped sending metrics".to_string())?
                    .map_err(|status| status.message().to_string())?
                    .ok_or("the host closed the metrics stream")?;
                if events.send(Event::Metrics(Ok(metrics_from_point(&point)))).await.is_err() {
                    return Ok(());
                }
            }
            _ = check.tick() => if !containers::has_viewers(server_id).await {
                return Ok(());
            },
        }
    }
}

/// One usage sample of every running container, read from the Docker socket by the host.
pub async fn collect_stats(mut client: Client) -> Option<Vec<ContainerStat>> {
    let collect = async {
        let request = StreamStatsRequest {
            stream: false,
            ..Default::default()
        };
        let mut stream = client.stream_container_stats(request).await.ok()?.into_inner();
        let mut containers = Vec::new();
        while let Some(frame) = stream.message().await.ok()? {
            containers.extend(parse_stats_line(&frame.json_line));
        }
        Some(containers)
    };
    timeout(Duration::from_secs(30), collect).await.ok()?
}

fn metrics_from_point(p: &agent_grpc::v1::ServerMetricPoint) -> Metrics {
    let gb = |v: f64| (v * 1e9) as u64;
    Metrics {
        cpu_percent: p.cpu,
        mem_used: gb(p.mem_used_gb),
        mem_total: gb(p.mem_total_gb),
        disk_used: gb(p.disk_used_gb),
        disk_total: gb(p.disk_total_gb),
        load1: p.load1,
        uptime_seconds: p.uptime,
        net_rx: p.network_in as u64,
        net_tx: p.network_out as u64,
        containers_running: 0,
    }
}

/// Parses one `docker stats --format {{json .}}` line. Compose containers are named
/// `<project>-<service>-<n>`, and the panel names projects after service ids.
pub fn parse_stats_line(line: &str) -> Option<ContainerStat> {
    let v: serde_json::Value = serde_json::from_str(line.trim()).ok()?;
    let name = v["Name"].as_str()?.to_string();
    let cpu = v["CPUPerc"]
        .as_str()?
        .trim()
        .trim_end_matches('%')
        .parse::<f64>()
        .ok()?;
    let (used, limit) = v["MemUsage"].as_str()?.split_once('/')?;
    let compose_project = name
        .split('-')
        .next()
        .filter(|p| p.parse::<u64>().is_ok() && name.matches('-').count() >= 2)
        .map(str::to_string);
    Some(ContainerStat {
        name,
        compose_project,
        cpu_percent: cpu.max(0.0),
        mem_used: parse_size(used)?,
        mem_limit: parse_size(limit)?,
    })
}

// ---- mailbox dispatch ------------------------------------------------------------------------

async fn dispatch_pending(session: &mut Session, client: &Client, events: &mpsc::Sender<Event>) {
    let pending = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(session.server_id()))
        .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
        .order_by(AgentCommand::id.asc())
        .limit(10)
        .get()
        .await
        .unwrap_or_default();

    for command in pending {
        let id = command.id;
        if !session.claim(id).await {
            continue;
        }
        match start_command(&command, client, events).await {
            Ok(task) => {
                tracing::debug!(id, "dispatched agent command over gRPC");
                session.track(id, task);
            }
            Err(error) => session.finish_command(id, 1, Some(error)).await,
        }
    }
}

async fn start_command(
    command: &AgentCommand,
    client: &Client,
    events: &mpsc::Sender<Event>,
) -> Result<AbortHandle, String> {
    let id = command.id;
    let (mut client, events) = (client.clone(), events.clone());
    let task = match command.kind.as_str() {
        KIND_INVOKE => {
            let p: InvokePayload =
                serde_json::from_str(&command.payload).map_err(|e| format!("Invalid payload: {e}"))?;
            tokio::spawn(async move {
                let done = run_invoke(&mut client, id, p, &events).await;
                let _ = events.send(done).await;
            })
        }
        KIND_MODULE_PUSH => {
            let p: ModulePushPayload =
                serde_json::from_str(&command.payload).map_err(|e| format!("Invalid payload: {e}"))?;
            let module = AgentModule::find(p.module_id)
                .await
                .map_err(|e| e.to_string())?
                .ok_or("The module no longer exists")?;
            let bytes = read_module(&module).await?;
            tokio::spawn(async move {
                let done = match push_module(&mut client, &module, bytes).await {
                    Ok(detail) => {
                        let _ = events.send(Event::Output(id, format!("{detail}\n"))).await;
                        Event::Done(id, 0, None)
                    }
                    Err(error) => Event::Done(id, 1, Some(error)),
                };
                let _ = events.send(done).await;
            })
        }
        KIND_MODULE_ROLLBACK => {
            let p: ModuleRollbackPayload =
                serde_json::from_str(&command.payload).map_err(|e| format!("Invalid payload: {e}"))?;
            tokio::spawn(async move {
                let done = match client
                    .rollback_module(agent_grpc::v1::RollbackModuleRequest { name: p.name })
                    .await
                {
                    Ok(ack) => {
                        let ack = ack.into_inner();
                        let ok = ack.status == ModuleStatus::RolledBack as i32;
                        Event::Done(id, i32::from(!ok), (!ok).then_some(ack.detail))
                    }
                    Err(error) => Event::Done(id, 1, Some(error.to_string())),
                };
                let _ = events.send(done).await;
            })
        }
        _ => {
            let kind: CommandKind =
                serde_json::from_str(&command.payload).map_err(|e| format!("Invalid command payload: {e}"))?;
            let (program, args, stdin) = kind.invocation();
            let request = ExecTaskRequest {
                command: shell_join(&program, &args),
                stdin: stdin.unwrap_or_default().into_bytes(),
                timeout_seconds: laravel::config().section::<Timeouts>().deploy_command_secs(),
                // Unique across database resets, so the host can refuse a second delivery.
                command_id: format!("{id}:{}", command.created_at),
                ..Default::default()
            };
            tokio::spawn(async move {
                let done = run_exec(&mut client, id, request, &events).await;
                let _ = events.send(done).await;
            })
        }
    };
    Ok(task.abort_handle())
}

async fn run_exec(client: &mut Client, id: u64, request: ExecTaskRequest, events: &mpsc::Sender<Event>) -> Event {
    let mut stream = match client.exec_task(request).await {
        Ok(r) => r.into_inner(),
        Err(error) => return Event::Done(id, 1, Some(error.message().to_string())),
    };
    loop {
        match stream.message().await {
            Ok(Some(frame)) => match ExecTaskOutputKind::try_from(frame.kind) {
                Ok(ExecTaskOutputKind::ExecTaskOutputStdout | ExecTaskOutputKind::ExecTaskOutputStderr) => {
                    let text = String::from_utf8_lossy(&frame.data).into_owned();
                    let _ = events.send(Event::Output(id, text)).await;
                }
                Ok(ExecTaskOutputKind::ExecTaskOutputExit) => return Event::Done(id, frame.exit_code, None),
                Ok(ExecTaskOutputKind::ExecTaskOutputError) => return Event::Done(id, 1, Some(frame.error)),
                _ => {}
            },
            Ok(None) => return Event::Done(id, 1, Some("host_runner closed the stream early".into())),
            Err(error) => return Event::Done(id, 1, Some(error.message().to_string())),
        }
    }
}

async fn run_invoke(client: &mut Client, id: u64, p: InvokePayload, events: &mpsc::Sender<Event>) -> Event {
    let request = InvokeRequest {
        module: p.module,
        action: p.action,
        payload: p.payload.into_bytes(),
        timeout_ms: p.timeout_ms,
        mem_limit_bytes: 0,
    };
    let mut stream = match client.invoke(request).await {
        Ok(r) => r.into_inner(),
        Err(error) => return Event::Done(id, 1, Some(error.message().to_string())),
    };
    while let Ok(Some(chunk)) = stream.message().await {
        let text = String::from_utf8_lossy(&chunk.data).into_owned();
        match InvokeChunkKind::try_from(chunk.kind) {
            Ok(InvokeChunkKind::InvokeChunkResult) => {
                let _ = events.send(Event::Output(id, text)).await;
                return Event::Done(id, 0, None);
            }
            Ok(InvokeChunkKind::InvokeChunkError) => return Event::Done(id, 1, Some(text)),
            Ok(InvokeChunkKind::InvokeChunkEvent) | Err(_) => {}
            Ok(_) => {
                let _ = events.send(Event::Output(id, text)).await;
            }
        }
    }
    Event::Done(id, 1, Some("host_runner closed the stream early".into()))
}

/// Quotes each word so `host_runner`'s shell-free word splitter reproduces the argv exactly.
pub fn shell_join(program: &str, args: &[String]) -> String {
    let quote = |word: &str| format!("'{}'", word.replace('\'', "'\\''"));
    std::iter::once(program)
        .chain(args.iter().map(String::as_str))
        .map(quote)
        .collect::<Vec<_>>()
        .join(" ")
}

// ---- module distribution ---------------------------------------------------------------------

async fn read_module(module: &AgentModule) -> Result<Vec<u8>, String> {
    let disk = storage::disk(&module.disk).map_err(|e| e.to_string())?;
    let bytes = disk.get(&module.storage_path).await.map_err(|e| e.to_string())?;
    Ok(bytes.to_vec())
}

/// Streams a module in 64 KiB chunks; the host verifies sha256, compiles, then swaps atomically.
pub async fn push_module(client: &mut Client, module: &AgentModule, bytes: Vec<u8>) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("The module file is empty".into());
    }
    let total = bytes.len() as u64;
    let chunks: Vec<ModuleChunk> = bytes
        .chunks(MAX_CHUNK_BYTES)
        .enumerate()
        .map(|(i, part)| ModuleChunk {
            name: if i == 0 { module.name.clone() } else { String::new() },
            version: if i == 0 { module.version.clone() } else { String::new() },
            sha256: if i == 0 { module.sha256.clone() } else { String::new() },
            total_size: if i == 0 { total } else { 0 },
            data: part.to_vec(),
            activate: true,
        })
        .collect();
    let ack = client
        .push_module(futures_util::stream::iter(chunks))
        .await
        .map_err(|e| e.message().to_string())?
        .into_inner();
    if ack.status == ModuleStatus::Loaded as i32 {
        Ok(format!("Loaded {} {} ({})", ack.name, ack.version, ack.sha256))
    } else {
        Err(format!("Host refused {}: {}", module.name, ack.detail))
    }
}

/// The newest published version of every module name.
pub async fn latest_modules() -> laravel::Result<Vec<AgentModule>> {
    let mut all = AgentModule::query().order_by(AgentModule::id.desc()).get().await?;
    let mut seen = std::collections::HashSet::new();
    all.retain(|m| seen.insert(m.name.clone()));
    Ok(all)
}

/// On connect: ask the host what it lacks and push exactly that.
async fn sync_modules(client: &Client, server_id: u64) {
    let desired = match latest_modules().await {
        Ok(desired) => desired,
        Err(error) => return tracing::warn!(server_id, %error, "Could not read published modules"),
    };
    if desired.is_empty() {
        return;
    }
    let request = ModuleSyncRequest {
        desired: desired
            .iter()
            .map(|m| ModuleInfo {
                name: m.name.clone(),
                sha256: m.sha256.clone(),
                version: m.version.clone(),
                size: m.size as u64,
            })
            .collect(),
    };
    let mut client = client.clone();
    let needed = match timeout(RPC_TIMEOUT, client.module_sync(request)).await {
        Ok(Ok(response)) => response.into_inner().needed,
        Ok(Err(error)) => return tracing::warn!(server_id, %error, "Could not sync host modules"),
        Err(_) => return tracing::warn!(server_id, "ModuleSync timed out"),
    };
    for module in desired.into_iter().filter(|m| needed.iter().any(|n| n.name == m.name)) {
        let mut client = client.clone();
        let is_monitor = module.name == "monitor";
        let sync = async move {
            let push = async {
                let bytes = read_module(&module).await?;
                push_module(&mut client, &module, bytes).await
            };
            match timeout(RPC_TIMEOUT, push).await {
                Ok(Ok(detail)) => tracing::info!(server_id, %detail, "module synced"),
                Ok(Err(error)) => tracing::warn!(server_id, %error, module = %module.name, "module sync failed"),
                Err(_) => tracing::warn!(server_id, module = %module.name, "module sync timed out"),
            }
        };
        if is_monitor {
            sync.await;
        } else {
            // Resolve the disk inside the application context when syncing off the session loop.
            let context = Context::current().expect("module sync runs inside the application");
            tokio::spawn(context.scope(sync));
        }
    }
}

/// Whether a server counts as connected over gRPC right now (for UI and tests).
pub fn is_grpc_live(server: &Server) -> bool {
    server.agent_protocol == "grpc" && server.agent_status == AgentStatus::Connected
}

#[cfg(test)]
#[path = "grpc_test.rs"]
mod tests;
