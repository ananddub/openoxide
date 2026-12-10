//! Wasmi interpreter with per-invocation linear-memory limits and a fuel budget.

use crate::abi::{IMPORT_MODULE, REQUIRED_EXPORTS};
use crate::capabilities::{exec, fs, http, procfs};
use agent_grpc::MAX_CHUNK_BYTES;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{Semaphore, mpsc};
use wasmi::errors::{ErrorKind, InstantiationError, LimiterError, MemoryError, TableError};
use wasmi::{Caller, Config, Engine, Error, Linker, Module, ResourceLimiter, Store, TrapCode};

const FUEL_PER_MILLISECOND: u64 = 5_000;
// Streaming deadlines can be minutes long while waiting on host I/O. Bound guest CPU separately.
const MAX_FUEL: u64 = 20_000_000;
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_EXEC_OUTPUT_TOTAL: usize = 256 * 1024;
const MAX_EVENTS: usize = 64;
const MAX_EVENT_BYTES: usize = 8 * 1024;
const MAX_CONCURRENT_RUNS: usize = 32;

#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub default_mem: u64,
    /// Host-side ceiling: a panel-supplied `mem_limit_bytes` can never exceed this.
    pub max_mem: u64,
    pub default_timeout: Duration,
    pub max_timeout: Duration,
    /// Ceiling for streaming `Invoke` runs, which may legitimately wait on long `exec`s (git, compose).
    pub max_stream_timeout: Duration,
    pub policy: exec::Policy,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            default_mem: 32 << 20,
            max_mem: 128 << 20,
            default_timeout: Duration::from_secs(10),
            max_timeout: Duration::from_secs(120),
            max_stream_timeout: Duration::from_secs(1800),
            policy: exec::Policy::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrapKind {
    None,
    Oom,
    Timeout,
    Panic,
}

#[derive(Debug, Default, Clone)]
pub struct RunRequest {
    pub op: String,
    pub args_json: String,
    pub timeout_ms: u32,
    pub mem_limit_bytes: u64,
}

#[derive(Debug)]
pub struct RunOutcome {
    pub ok: bool,
    pub output: String,
    pub error: String,
    pub trap: TrapKind,
    pub duration: Duration,
    pub events: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkKind {
    Data,
    Stdout,
    Stderr,
    Event,
    /// Terminal frames, only ever produced by the host after the guest returned.
    Result,
    Error,
}

#[derive(Debug)]
pub struct Chunk {
    pub kind: ChunkKind,
    pub name: String,
    pub data: Vec<u8>,
    pub trap: TrapKind,
    pub duration: Duration,
}

impl Chunk {
    /// The final frame of a streaming run; blocks while the consumer is slow.
    pub fn terminal(outcome: &RunOutcome) -> Self {
        let (kind, text) = if outcome.ok {
            (ChunkKind::Result, &outcome.output)
        } else {
            (ChunkKind::Error, &outcome.error)
        };
        Self {
            kind,
            name: String::new(),
            data: text.clone().into_bytes(),
            trap: outcome.trap,
            duration: outcome.duration,
        }
    }
}

enum PushError {
    Cancelled,
    Timeout,
}

/// Bounded output channel for streaming runs. A full channel blocks the guest (back-pressure),
/// a dropped receiver cancels it.
#[derive(Clone)]
pub struct Sink {
    tx: mpsc::Sender<Chunk>,
}

impl Sink {
    pub fn new(tx: mpsc::Sender<Chunk>) -> Self {
        Self { tx }
    }

    pub fn is_cancelled(&self) -> bool {
        self.tx.is_closed()
    }

    fn push(&self, kind: ChunkKind, name: &str, data: &[u8], deadline: Instant) -> Result<(), PushError> {
        let pieces: Vec<&[u8]> = if data.is_empty() {
            vec![data]
        } else {
            data.chunks(MAX_CHUNK_BYTES).collect()
        };
        for piece in pieces {
            let mut chunk = Chunk {
                kind,
                name: name.to_string(),
                data: piece.to_vec(),
                trap: TrapKind::None,
                duration: Duration::ZERO,
            };
            loop {
                match self.tx.try_send(chunk) {
                    Ok(()) => break,
                    Err(mpsc::error::TrySendError::Closed(_)) => return Err(PushError::Cancelled),
                    Err(mpsc::error::TrySendError::Full(back)) => {
                        if Instant::now() >= deadline {
                            return Err(PushError::Timeout);
                        }
                        chunk = back;
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            }
        }
        Ok(())
    }
}

struct Limits {
    memory_bytes: usize,
}

impl ResourceLimiter for Limits {
    fn memory_growing(&mut self, _: usize, desired: usize, maximum: Option<usize>) -> Result<bool, LimiterError> {
        if desired > self.memory_bytes || maximum.is_some_and(|max| desired > max) {
            return Err(LimiterError::ResourceLimiterDeniedAllocation);
        }
        Ok(true)
    }

    fn table_growing(&mut self, _: usize, desired: usize, maximum: Option<usize>) -> Result<bool, LimiterError> {
        if desired > 10_000 || maximum.is_some_and(|max| desired > max) {
            return Err(LimiterError::ResourceLimiterDeniedAllocation);
        }
        Ok(true)
    }

    // Wasmi also reports fuel exhaustion through these hooks. Preserve that trap.
    fn memory_grow_failed(&mut self, error: &MemoryError) -> Result<(), LimiterError> {
        match error {
            MemoryError::OutOfFuel { .. } => Ok(()),
            _ => Err(LimiterError::ResourceLimiterDeniedAllocation),
        }
    }

    fn table_grow_failed(&mut self, error: &TableError) -> Result<(), LimiterError> {
        match error {
            TableError::OutOfFuel { .. } => Ok(()),
            _ => Err(LimiterError::ResourceLimiterDeniedAllocation),
        }
    }

    fn instances(&self) -> usize {
        1
    }

    fn memories(&self) -> usize {
        1
    }

    fn tables(&self) -> usize {
        4
    }
}

struct HostState {
    limits: Limits,
    policy: exec::Policy,
    deadline: Instant,
    buffered: Vec<u8>,
    response: Vec<u8>,
    exec_bytes: usize,
    events: Vec<(String, String)>,
    sink: Option<Sink>,
}

pub struct Sandbox {
    engine_config: Config,
    runs: Semaphore,
    pub config: SandboxConfig,
}

pub struct CompiledModule {
    module: Module,
    linker: Linker<HostState>,
}

impl std::fmt::Debug for CompiledModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.module.fmt(f)
    }
}

impl Sandbox {
    pub fn new(config: SandboxConfig) -> Result<Arc<Self>, Error> {
        let mut engine_config = Config::default();
        engine_config.consume_fuel(true).set_max_stack_height(512 * 1024);
        Ok(Arc::new(Self {
            engine_config,
            runs: Semaphore::new(MAX_CONCURRENT_RUNS),
            config,
        }))
    }

    pub fn compile(&self, wasm: &[u8]) -> Result<CompiledModule, Error> {
        // The engine owns translated code. Give each module its own engine so that
        // retiring a module releases that code once the last invocation finishes.
        let engine = Engine::new(&self.engine_config);
        let module = Module::new(&engine, wasm)?;
        for need in REQUIRED_EXPORTS {
            if module.get_export(need).is_none() {
                return Err(Error::new(format!("module is missing required export `{need}`")));
            }
        }
        let linker = build_linker(&engine)?;
        Ok(CompiledModule { module, linker })
    }

    /// Instantiation under the same limits as a real run proves the module links and fits.
    pub fn smoke_test(&self, module: &CompiledModule) -> Result<(), Error> {
        let mut store = self.store(module, self.config.default_mem, Duration::from_secs(2), None);
        module.linker.instantiate_and_start(&mut store, &module.module)?;
        Ok(())
    }

    fn store(&self, module: &CompiledModule, mem: u64, timeout: Duration, sink: Option<Sink>) -> Store<HostState> {
        let state = HostState {
            limits: Limits {
                memory_bytes: usize::try_from(mem.min(self.config.max_mem)).unwrap_or(usize::MAX),
            },
            policy: self.config.policy.clone(),
            deadline: Instant::now() + timeout,
            buffered: Vec::new(),
            response: Vec::new(),
            exec_bytes: 0,
            events: Vec::new(),
            sink,
        };
        let mut store = Store::new(module.module.engine(), state);
        store.limiter(|s| &mut s.limits);
        store.call_hook(|state, _| {
            if Instant::now() >= state.deadline {
                return Err(TrapCode::OutOfFuel.into());
            }
            Ok(())
        });
        let fuel = timeout.as_millis().saturating_mul(u128::from(FUEL_PER_MILLISECOND));
        store
            .set_fuel(fuel.clamp(1, u128::from(MAX_FUEL)) as u64)
            .expect("fuel is enabled on the sandbox engine");
        store
    }

    /// Blocking; call from `spawn_blocking`. Never panics on guest misbehaviour.
    pub fn run(&self, module: &CompiledModule, req: &RunRequest) -> RunOutcome {
        self.run_with(module, req, None)
    }

    /// Like [`run`](Self::run) but guest output (`emit_chunk`, streamed `exec`, events) goes to `sink`.
    pub fn run_stream(&self, module: &CompiledModule, req: &RunRequest, sink: Sink) -> RunOutcome {
        self.run_with(module, req, Some(sink))
    }

    fn run_with(&self, module: &CompiledModule, req: &RunRequest, sink: Option<Sink>) -> RunOutcome {
        let started = Instant::now();
        let mem = match req.mem_limit_bytes {
            0 => self.config.default_mem,
            n => n.min(self.config.max_mem),
        };
        let ceiling = if sink.is_some() {
            self.config.max_stream_timeout
        } else {
            self.config.max_timeout
        };
        let timeout = match req.timeout_ms {
            0 => self.config.default_timeout,
            n => Duration::from_millis(n as u64).min(ceiling),
        };
        let permit = self.runs.try_acquire();
        let mut store = self.store(module, mem, timeout, sink);
        let result = match &permit {
            Ok(_) => self.invoke(&mut store, module, req),
            Err(_) => Err(Error::new("too many concurrent Wasm invocations")),
        };
        let duration = started.elapsed();
        let state = store.data_mut();
        let events = std::mem::take(&mut state.events);
        let response = String::from_utf8(std::mem::take(&mut state.response))
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
        let (ok, output, error, trap) = match result {
            Ok(0) => (true, response, String::new(), TrapKind::None),
            Ok(_) => (false, String::new(), response, TrapKind::None),
            Err(e) => {
                let kind = match (e.as_trap_code(), e.kind()) {
                    (Some(TrapCode::OutOfFuel), _) => TrapKind::Timeout,
                    (Some(TrapCode::GrowthOperationLimited), _)
                    | (
                        _,
                        ErrorKind::Instantiation(
                            InstantiationError::FailedToInstantiateMemory(MemoryError::ResourceLimiterDeniedAllocation)
                            | InstantiationError::FailedToInstantiateTable(TableError::ResourceLimiterDeniedAllocation)
                            | InstantiationError::TooManyMemories
                            | InstantiationError::TooManyTables,
                        ),
                    ) => TrapKind::Oom,
                    _ => TrapKind::Panic,
                };
                let error = if kind == TrapKind::Timeout {
                    "invocation timeout (deadline or Wasm fuel exhausted)".into()
                } else {
                    e.to_string()
                };
                (false, String::new(), error, kind)
            }
        };
        RunOutcome {
            ok,
            output,
            error,
            trap,
            duration,
            events,
        }
    }

    fn invoke(&self, store: &mut Store<HostState>, module: &CompiledModule, req: &RunRequest) -> Result<i32, Error> {
        let instance = module.linker.instantiate_and_start(&mut *store, &module.module)?;
        let memory = instance
            .get_memory(&mut *store, "memory")
            .ok_or_else(|| Error::new("no memory export"))?;
        let alloc = instance.get_typed_func::<i32, i32>(&mut *store, "alloc")?;
        let handle = instance.get_typed_func::<(i32, i32, i32, i32), i32>(&mut *store, "handle")?;
        let put = |store: &mut Store<HostState>, bytes: &[u8]| -> Result<i32, Error> {
            let ptr = alloc.call(&mut *store, bytes.len() as i32)?;
            memory.write(&mut *store, ptr as u32 as usize, bytes)?;
            Ok(ptr)
        };
        let op_ptr = put(store, req.op.as_bytes())?;
        let args_ptr = put(store, req.args_json.as_bytes())?;
        handle.call(
            &mut *store,
            (op_ptr, req.op.len() as i32, args_ptr, req.args_json.len() as i32),
        )
    }
}

fn guest_bytes(caller: &mut Caller<'_, HostState>, ptr: i32, len: i32) -> Option<Vec<u8>> {
    let mem = caller.get_export("memory")?.into_memory()?;
    let start = ptr as u32 as usize;
    let end = start.checked_add(len as u32 as usize)?;
    mem.data(&*caller).get(start..end).map(<[u8]>::to_vec)
}

fn guest_str(caller: &mut Caller<'_, HostState>, ptr: i32, len: i32) -> Option<String> {
    String::from_utf8(guest_bytes(caller, ptr, len)?).ok()
}

fn json_arg<T: serde::de::DeserializeOwned>(c: &mut Caller<'_, HostState>, ptr: i32, len: i32) -> Result<T, String> {
    let raw = guest_bytes(c, ptr, len).ok_or("bad guest pointer")?;
    serde_json::from_slice(&raw).map_err(|e| format!("bad request: {e}"))
}

/// Why a host call aborts the guest instead of returning an error value.
enum Fatal {
    Cancelled,
    Timeout,
    Reply(String),
}

impl From<&str> for Fatal {
    fn from(s: &str) -> Self {
        Fatal::Reply(s.to_string())
    }
}
impl From<String> for Fatal {
    fn from(s: String) -> Self {
        Fatal::Reply(s)
    }
}

impl Fatal {
    fn trap(self) -> Error {
        match self {
            Fatal::Timeout => TrapCode::OutOfFuel.into(),
            Fatal::Cancelled => Error::new("invocation cancelled by the caller"),
            Fatal::Reply(message) => Error::new(message),
        }
    }
}

/// Buffer a payload for `result_read`; negative return signals an error message.
fn reply(caller: &mut Caller<'_, HostState>, r: Result<Vec<u8>, String>) -> i32 {
    let (bytes, sign) = match r {
        Ok(b) => (b, 1),
        Err(e) => (e.into_bytes(), -1),
    };
    let mut bytes = bytes;
    bytes.truncate(MAX_OUTPUT);
    let n = bytes.len() as i32;
    caller.data_mut().buffered = bytes;
    n * sign
}

fn build_linker(engine: &Engine) -> Result<Linker<HostState>, Error> {
    let mut l = Linker::new(engine);
    let m = IMPORT_MODULE;

    l.func_wrap(
        m,
        "exec",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> Result<i32, Error> {
            let result = (|| -> Result<Vec<u8>, Fatal> {
                let raw = guest_bytes(&mut c, ptr, len).ok_or("bad guest pointer")?;
                let req: exec::ExecRequest =
                    serde_json::from_slice(&raw).map_err(|e| format!("bad exec request: {e}"))?;
                let deadline = c.data().deadline;
                let remaining = deadline.saturating_duration_since(Instant::now());
                let wanted = req.timeout_ms.map(Duration::from_millis).unwrap_or(remaining);
                let timeout = wanted.min(remaining);
                if let (true, Some(sink)) = (req.stream, c.data().sink.clone()) {
                    struct Forward {
                        sink: Sink,
                        deadline: Instant,
                        failure: Option<PushError>,
                    }
                    impl exec::Sink for Forward {
                        fn chunk(&mut self, pipe: exec::Pipe, data: &[u8]) -> bool {
                            let kind = match pipe {
                                exec::Pipe::Stdout => ChunkKind::Stdout,
                                exec::Pipe::Stderr => ChunkKind::Stderr,
                            };
                            match self.sink.push(kind, "", data, self.deadline) {
                                Ok(()) => true,
                                Err(e) => {
                                    self.failure = Some(e);
                                    false
                                }
                            }
                        }
                        fn cancelled(&self) -> bool {
                            self.sink.is_cancelled()
                        }
                    }
                    let mut fwd = Forward {
                        sink,
                        deadline,
                        failure: None,
                    };
                    let policy = c.data().policy.clone();
                    let res = exec::run_streaming(&policy, &req, timeout, &mut fwd);
                    return match (res, fwd.failure) {
                        (_, Some(PushError::Cancelled)) | (Err(exec::ExecError::Cancelled), _) => Err(Fatal::Cancelled),
                        (_, Some(PushError::Timeout)) => Err(Fatal::Timeout),
                        (Ok(exit), None) => Ok(serde_json::json!({"exit": exit, "stdout": "", "stderr": ""})
                            .to_string()
                            .into_bytes()),
                        (Err(e), None) => Err(Fatal::Reply(e.to_string())),
                    };
                }
                let left = MAX_EXEC_OUTPUT_TOTAL.saturating_sub(c.data().exec_bytes);
                let out = exec::run(&c.data().policy, &req, timeout, left).map_err(|e| Fatal::Reply(e.to_string()))?;
                c.data_mut().exec_bytes += out.stdout.len() + out.stderr.len();
                Ok(serde_json::json!({
                    "exit": out.exit,
                    "stdout": String::from_utf8_lossy(&out.stdout),
                    "stderr": String::from_utf8_lossy(&out.stderr),
                })
                .to_string()
                .into_bytes())
            })();
            match result {
                Ok(bytes) => Ok(reply(&mut c, Ok(bytes))),
                Err(Fatal::Reply(e)) => Ok(reply(&mut c, Err(e))),
                Err(fatal) => Err(fatal.trap()),
            }
        },
    )?;

    l.func_wrap(
        m,
        "fs_read",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
            let r = json_arg::<fs::PathRequest>(&mut c, ptr, len).and_then(|req| fs::read(&c.data().policy, &req));
            reply(&mut c, r)
        },
    )?;
    l.func_wrap(
        m,
        "fs_list",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
            let r = json_arg::<fs::PathRequest>(&mut c, ptr, len).and_then(|req| fs::list(&c.data().policy, &req));
            reply(&mut c, r)
        },
    )?;
    l.func_wrap(
        m,
        "fs_write",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
            let r = json_arg::<fs::WriteRequest>(&mut c, ptr, len)
                .and_then(|req| fs::atomic_write(&c.data().policy, &req))
                .map(|n| n.to_string().into_bytes());
            reply(&mut c, r)
        },
    )?;

    l.func_wrap(
        m,
        "unix_http",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
            let r = json_arg::<http::HttpRequest>(&mut c, ptr, len).and_then(|req| {
                let sink = c.data().sink.clone();
                let cancelled = move || sink.as_ref().is_some_and(Sink::is_cancelled);
                http::request_buffered(&c.data().policy, &req, c.data().deadline, &cancelled)
                    .map(|v| v.to_string().into_bytes())
            });
            reply(&mut c, r)
        },
    )?;

    // Streams the response body as `Data` chunks (docker logs/events); only inside `Invoke`.
    l.func_wrap(
        m,
        "unix_http_stream",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> Result<i32, Error> {
            let Some(sink) = c.data().sink.clone() else {
                return Ok(reply(
                    &mut c,
                    Err("unix_http_stream is only available inside Invoke".into()),
                ));
            };
            let deadline = c.data().deadline;
            let mut failure = None;
            let r = json_arg::<http::HttpRequest>(&mut c, ptr, len).and_then(|req| {
                let probe = sink.clone();
                http::request(
                    &c.data().policy,
                    &req,
                    deadline,
                    &move || probe.is_cancelled(),
                    &mut |data| match sink.push(ChunkKind::Data, "", data, deadline) {
                        Ok(()) => true,
                        Err(e) => {
                            failure = Some(e);
                            false
                        }
                    },
                )
                .map(|h| {
                    serde_json::json!({"status": h.status, "headers": h.headers})
                        .to_string()
                        .into_bytes()
                })
            });
            match failure {
                Some(PushError::Cancelled) => Err(Fatal::Cancelled.trap()),
                Some(PushError::Timeout) => Err(Fatal::Timeout.trap()),
                None => Ok(reply(&mut c, r)),
            }
        },
    )?;

    l.func_wrap(
        m,
        "emit_chunk",
        |mut c: Caller<'_, HostState>, kind: i32, ptr: i32, len: i32| -> Result<i32, Error> {
            let Some(sink) = c.data().sink.clone() else {
                return Ok(-1);
            };
            let Some(bytes) = guest_bytes(&mut c, ptr, len) else {
                return Ok(-1);
            };
            let kind = match kind {
                2 => ChunkKind::Stdout,
                3 => ChunkKind::Stderr,
                _ => ChunkKind::Data,
            };
            match sink.push(kind, "", &bytes, c.data().deadline) {
                Ok(()) => Ok(0),
                Err(PushError::Cancelled) => Err(Fatal::Cancelled.trap()),
                Err(PushError::Timeout) => Err(Fatal::Timeout.trap()),
            }
        },
    )?;

    l.func_wrap(
        m,
        "read_proc",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
            let r = guest_str(&mut c, ptr, len)
                .ok_or_else(|| "bad guest pointer".to_string())
                .and_then(|p| procfs::read_proc(&p))
                .map(String::into_bytes);
            reply(&mut c, r)
        },
    )?;

    l.func_wrap(
        m,
        "disk_usage",
        |mut c: Caller<'_, HostState>, ptr: i32, len: i32| -> i32 {
            let r = guest_str(&mut c, ptr, len)
                .ok_or_else(|| "bad guest pointer".to_string())
                .and_then(|p| procfs::disk_usage(&p))
                .map(|(u, t)| format!("{u},{t}").into_bytes());
            reply(&mut c, r)
        },
    )?;

    l.func_wrap(
        m,
        "result_read",
        |mut c: Caller<'_, HostState>, dst: i32, cap: i32| -> i32 {
            let Some(mem) = c.get_export("memory").and_then(|e| e.into_memory()) else {
                return -1;
            };
            let data = std::mem::take(&mut c.data_mut().buffered);
            let n = data.len().min(cap as u32 as usize);
            if mem.write(&mut c, dst as u32 as usize, &data[..n]).is_err() {
                return -1;
            }
            n as i32
        },
    )?;

    l.func_wrap(m, "respond", |mut c: Caller<'_, HostState>, ptr: i32, len: i32| {
        if let Some(b) = guest_bytes(&mut c, ptr, len).filter(|b| b.len() <= MAX_OUTPUT) {
            c.data_mut().response = b;
        }
    })?;

    l.func_wrap(
        m,
        "emit_event",
        |mut c: Caller<'_, HostState>, np: i32, nl: i32, jp: i32, jl: i32| {
            if c.data().events.len() >= MAX_EVENTS || jl as u32 as usize > MAX_EVENT_BYTES {
                return;
            }
            if let (Some(n), Some(j)) = (guest_str(&mut c, np, nl), guest_str(&mut c, jp, jl)) {
                if let Some(sink) = c.data().sink.clone() {
                    let _ = sink.push(ChunkKind::Event, &n, j.as_bytes(), c.data().deadline);
                }
                c.data_mut().events.push((n, j));
            }
        },
    )?;

    l.func_wrap(
        m,
        "log",
        |mut c: Caller<'_, HostState>, level: i32, ptr: i32, len: i32| {
            if let Some(msg) = guest_str(&mut c, ptr, len.min(4096)) {
                match level {
                    0 => tracing::error!(target: "guest", "{msg}"),
                    1 => tracing::warn!(target: "guest", "{msg}"),
                    2 => tracing::info!(target: "guest", "{msg}"),
                    _ => tracing::debug!(target: "guest", "{msg}"),
                }
            }
        },
    )?;
    Ok(l)
}
