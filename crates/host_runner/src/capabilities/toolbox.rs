//! Toolbox mode: allow-listed programs run through the Engine API inside one long-lived
//! container, so the host itself needs nothing but Docker.

use super::exec::{ExecError, ExecRequest, Pipe, Policy, Sink};
use super::http::{self, HttpRequest};
use serde_json::{Value, json};
use std::io::{ErrorKind, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const DEFAULT_IMAGE: &str = "dubeyanand/openoxide-toolbox:latest";
pub const DEFAULT_CONTAINER: &str = "openoxide-toolbox";
const CONTAINER_SOCKET: &str = "/var/run/docker.sock";
const POLL: Duration = Duration::from_millis(50);
const CLEANUP_BUDGET: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toolbox {
    pub image: String,
    pub container: String,
}

impl Default for Toolbox {
    fn default() -> Self {
        Self {
            image: DEFAULT_IMAGE.into(),
            container: DEFAULT_CONTAINER.into(),
        }
    }
}

pub fn has_socket(policy: &Policy) -> bool {
    policy.unix_sockets.iter().any(|s| s.exists())
}

impl Toolbox {
    /// Reads `--toolbox-image` / `--toolbox-container` (which win) and their `OPENOXIDE_TOOLBOX_*`
    /// variables, removing the flags from `args`. `None` when neither is set.
    pub fn from_settings(args: &mut Vec<String>, env: impl Fn(&str) -> Option<String>) -> Result<Option<Self>, String> {
        let mut setting = |flag: &str, key: &str| -> Result<Option<String>, String> {
            let mut value = env(key);
            while let Some(at) = args
                .iter()
                .position(|a| a == flag || a.strip_prefix(flag).is_some_and(|rest| rest.starts_with('=')))
            {
                let found = args.remove(at);
                value = Some(match found.split_once('=') {
                    Some((_, v)) => v.to_string(),
                    None if at < args.len() => args.remove(at),
                    None => return Err(format!("{flag} needs a value")),
                });
            }
            Ok(value.filter(|v| !v.is_empty()))
        };
        let image = setting("--toolbox-image", "OPENOXIDE_TOOLBOX_IMAGE")?;
        let container = setting("--toolbox-container", "OPENOXIDE_TOOLBOX_CONTAINER")?;
        if image.is_none() && container.is_none() {
            return Ok(None);
        }
        let container = container.unwrap_or_else(|| DEFAULT_CONTAINER.into());
        // The name is interpolated into Engine API paths.
        let valid = container.starts_with(|c: char| c.is_ascii_alphanumeric())
            && container
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'));
        if !valid {
            return Err(format!("invalid toolbox container name `{container}`"));
        }
        Ok(Some(Self {
            image: image.unwrap_or_else(|| DEFAULT_IMAGE.into()),
            container,
        }))
    }

    /// Body of `POST /containers/create`. Roots are mounted at their host paths so that
    /// arguments and working directories mean the same thing on both sides.
    pub fn create_body(&self, policy: &Policy) -> Value {
        let mut binds = vec![format!("{}:{CONTAINER_SOCKET}", socket(policy))];
        for root in &policy.fs_roots {
            let real = root.canonicalize().unwrap_or_else(|_| root.clone());
            for path in [root.clone(), real] {
                let bind = format!("{0}:{0}", path.display());
                if !binds.contains(&bind) {
                    binds.push(bind);
                }
            }
        }
        json!({
            "Image": self.image,
            "Cmd": ["sleep", "infinity"],
            "Labels": {"io.openoxide.toolbox": "true"},
            "HostConfig": {
                "Binds": binds,
                "Init": true,
                "NetworkMode": "host",
                "RestartPolicy": {"Name": "unless-stopped"},
            },
        })
    }

    /// Body of `POST /containers/{name}/exec`.
    pub fn exec_body(&self, policy: &Policy, req: &ExecRequest, cwd: Option<&Path>) -> Value {
        self.exec_body_with_env(policy, req, &[], cwd)
    }

    /// Like [`exec_body`](Self::exec_body), with the variables an `env` wrapper asked for.
    pub fn exec_body_with_env(
        &self,
        policy: &Policy,
        req: &ExecRequest,
        extra_env: &[(String, String)],
        cwd: Option<&Path>,
    ) -> Value {
        let mut env = vec!["GIT_TERMINAL_PROMPT=0".to_string()];
        // Host values are forwarded only when they still resolve inside the container.
        if let Ok(host) = std::env::var("DOCKER_HOST")
            && !host.starts_with("unix://")
        {
            env.push(format!("DOCKER_HOST={host}"));
        }
        if let Some(config) = std::env::var_os("DOCKER_CONFIG").map(PathBuf::from)
            && policy.fs_roots.iter().any(|root| config.starts_with(root))
        {
            env.push(format!("DOCKER_CONFIG={}", config.display()));
        }
        env.extend(extra_env.iter().map(|(key, value)| format!("{key}={value}")));
        let mut cmd = vec![req.program.clone()];
        cmd.extend(req.args.iter().cloned());
        let mut body = json!({
            "AttachStdin": req.stdin.is_some(),
            "AttachStdout": true,
            "AttachStderr": true,
            "Tty": false,
            "Env": env,
            "Cmd": cmd,
        });
        if let Some(cwd) = cwd {
            body["WorkingDir"] = json!(cwd.display().to_string());
        }
        body
    }
}

fn socket(policy: &Policy) -> String {
    policy
        .unix_sockets
        .iter()
        .find(|s| s.exists())
        .or(policy.unix_sockets.first())
        .map_or_else(|| CONTAINER_SOCKET.into(), |s| s.display().to_string())
}

struct Engine<'a> {
    policy: &'a Policy,
    socket: String,
    deadline: Instant,
}

impl Engine<'_> {
    fn call(
        &self,
        method: &str,
        path: String,
        body: Option<Value>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<(u16, Value), ExecError> {
        let request = HttpRequest {
            socket: Some(self.socket.clone()),
            host: None,
            method: method.into(),
            path,
            headers: [("Content-Type".to_string(), "application/json".to_string())].into(),
            body: body.map(|b| b.to_string()),
            timeout_ms: None,
        };
        let (head, body, _) =
            http::request_body(self.policy, &request, self.deadline, cancelled).map_err(|e| match e.as_str() {
                "timeout" => ExecError::Timeout,
                "cancelled" => ExecError::Cancelled,
                _ => ExecError::Spawn(format!("docker: {e}")),
            })?;
        Ok((head.status, serde_json::from_slice(&body).unwrap_or(Value::Null)))
    }

    fn pull(&self, image: &str, cancelled: &dyn Fn() -> bool) -> Result<(), ExecError> {
        let request = HttpRequest {
            socket: Some(self.socket.clone()),
            host: None,
            method: "POST".into(),
            path: pull_path(image),
            headers: Default::default(),
            body: None,
            timeout_ms: None,
        };
        let mut line = Vec::new();
        let mut stream_error: Option<String> = None;
        let head = http::request(self.policy, &request, self.deadline, cancelled, &mut |chunk| {
            for &byte in chunk {
                if byte == b'\n' {
                    if let Ok(val) = serde_json::from_slice::<Value>(&line)
                        && let Some(err) = val["error"].as_str()
                    {
                        stream_error = Some(err.to_string());
                    }
                    line.clear();
                } else {
                    line.push(byte);
                }
            }
            stream_error.is_none()
        })
        .map_err(|e| match e.as_str() {
            "timeout" => ExecError::Timeout,
            "cancelled" => ExecError::Cancelled,
            _ => ExecError::Spawn(format!("docker: {e}")),
        })?;
        if !line.is_empty()
            && let Ok(val) = serde_json::from_slice::<Value>(&line)
            && let Some(err) = val["error"].as_str()
        {
            stream_error = Some(err.to_string());
        }
        if let Some(err) = stream_error {
            return Err(ExecError::Spawn(format!("toolbox pull failed: {err}")));
        }
        if head.status != 200 {
            return Err(ExecError::Spawn(format!("toolbox pull failed ({})", head.status)));
        }
        Ok(())
    }
}

fn pull_path(image: &str) -> String {
    if image.contains('@') {
        return format!("/images/create?fromImage={image}");
    }
    let after_slash = image.rsplit('/').next().unwrap_or(image);
    match after_slash.split_once(':') {
        Some(_) => {
            let (repo, tag) = image.rsplit_once(':').unwrap();
            format!("/images/create?fromImage={repo}&tag={tag}")
        }
        None => format!("/images/create?fromImage={image}&tag=latest"),
    }
}

fn failed(action: &str, status: u16, body: &Value) -> ExecError {
    let message = body["message"].as_str().unwrap_or("no detail");
    ExecError::Spawn(format!("toolbox {action} failed ({status}): {message}"))
}

/// Creates and starts the toolbox container unless it is already running.
fn ensure(engine: &Engine, toolbox: &Toolbox, cancelled: &dyn Fn() -> bool) -> Result<(), ExecError> {
    let name = &toolbox.container;
    let (status, info) = engine.call("GET", format!("/containers/{name}/json"), None, cancelled)?;
    match status {
        200 if info["State"]["Running"] == true => return Ok(()),
        200 => {}
        404 => {
            let body = toolbox.create_body(engine.policy);
            let path = format!("/containers/create?name={name}");
            let (mut status, mut reply) = engine.call("POST", path.clone(), Some(body.clone()), cancelled)?;
            if status == 404 {
                engine.pull(&toolbox.image, cancelled)?;
                (status, reply) = engine.call("POST", path, Some(body), cancelled)?;
            }
            // 409: a concurrent exec created it first.
            if status != 201 && status != 409 {
                return Err(failed("create", status, &reply));
            }
        }
        _ => return Err(failed("inspect", status, &info)),
    }
    let (status, reply) = engine.call("POST", format!("/containers/{name}/start"), None, cancelled)?;
    match status {
        204 | 304 => Ok(()),
        _ => Err(failed("start", status, &reply)),
    }
}

fn create_exec(
    engine: &Engine,
    container: &str,
    body: Value,
    cancelled: &dyn Fn() -> bool,
) -> Result<String, ExecError> {
    let path = format!("/containers/{container}/exec");
    let (status, reply) = engine.call("POST", path, Some(body), cancelled)?;
    match reply["Id"].as_str() {
        Some(id) if status == 201 => Ok(id.to_string()),
        _ => Err(failed("exec", status, &reply)),
    }
}

/// Toolbox counterpart of the host spawn in `exec::run_streaming`; `req` is already validated.
pub(crate) fn run(
    policy: &Policy,
    toolbox: &Toolbox,
    req: &ExecRequest,
    env: &[(String, String)],
    cwd: Option<&Path>,
    timeout: Duration,
    sink: &mut dyn Sink,
) -> Result<i32, ExecError> {
    let engine = Engine {
        policy,
        socket: socket(policy),
        deadline: Instant::now() + timeout,
    };
    ensure(&engine, toolbox, &|| sink.cancelled())?;
    let body = toolbox.exec_body_with_env(policy, req, env, cwd);
    let id = create_exec(&engine, &toolbox.container, body, &|| sink.cancelled())?;
    let outcome = attach(&engine, &id, req.stdin.as_deref(), sink).and_then(|()| exit_code(&engine, &id, sink));
    if outcome.is_err() {
        // Closing the stream leaves the process running; the Engine API has no exec kill.
        kill(&engine, &toolbox.container, &id);
    }
    outcome
}

fn check(deadline: Instant, sink: &dyn Sink) -> Result<(), ExecError> {
    if sink.cancelled() {
        Err(ExecError::Cancelled)
    } else if Instant::now() >= deadline {
        Err(ExecError::Timeout)
    } else {
        Ok(())
    }
}

/// Starts the exec on a hijacked connection and forwards its multiplexed output until EOF.
fn attach(engine: &Engine, id: &str, stdin: Option<&str>, sink: &mut dyn Sink) -> Result<(), ExecError> {
    let io = |e: std::io::Error| ExecError::Spawn(format!("docker exec stream: {e}"));
    let mut stream = UnixStream::connect(&engine.socket).map_err(io)?;
    stream.set_read_timeout(Some(POLL)).map_err(io)?;
    stream.set_write_timeout(Some(CLEANUP_BUDGET)).map_err(io)?;
    let body = json!({"Detach": false, "Tty": false}).to_string();
    write!(
        stream,
        "POST /exec/{id}/start HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: tcp\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .map_err(io)?;

    let mut pending = Vec::new();
    let mut buf = [0u8; 16 * 1024];
    let mut started = false;
    let mut writer = None;
    let result = loop {
        if !started && let Some(end) = pending.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&pending[..end]).into_owned();
            let status = head.split_whitespace().nth(1).unwrap_or("");
            if status != "101" && status != "200" {
                break Err(ExecError::Spawn(format!("toolbox exec start failed ({status})")));
            }
            pending.drain(..end + 4);
            started = true;
            if let Some(data) = stdin {
                let data = data.to_string();
                let mut input = stream.try_clone().map_err(io)?;
                input.set_write_timeout(None).map_err(io)?;
                writer = Some(std::thread::spawn(move || {
                    let _ = input.write_all(data.as_bytes());
                    let _ = input.shutdown(Shutdown::Write);
                }));
            }
        }
        if started && let Err(e) = forward(&mut pending, sink) {
            break Err(e);
        }
        if let Err(e) = check(engine.deadline, sink) {
            break Err(e);
        }
        match stream.read(&mut buf) {
            Ok(0) if started => break Ok(()),
            Ok(0) => break Err(ExecError::Spawn("docker closed the exec stream".into())),
            Ok(n) => pending.extend_from_slice(&buf[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) => {}
            Err(e) => break Err(io(e)),
        }
    };
    // Unblocks a stdin writer whose process never read its input.
    let _ = stream.shutdown(Shutdown::Both);
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    result
}

/// Drains complete `[stream, 0, 0, 0, len:u32be]` frames from `pending`.
fn forward(pending: &mut Vec<u8>, sink: &mut dyn Sink) -> Result<(), ExecError> {
    while pending.len() >= 8 {
        let size = u32::from_be_bytes([pending[4], pending[5], pending[6], pending[7]]) as usize;
        let pipe = if pending[0] == 2 { Pipe::Stderr } else { Pipe::Stdout };
        // The daemon splits output into small frames; a huge length means a corrupt stream.
        if size > 1 << 20 {
            return Err(ExecError::Spawn("oversized docker stream frame".into()));
        }
        if pending.len() < 8 + size {
            break;
        }
        if !sink.chunk(pipe, &pending[8..8 + size]) {
            return Err(ExecError::Limit);
        }
        pending.drain(..8 + size);
    }
    Ok(())
}

fn exit_code(engine: &Engine, id: &str, sink: &dyn Sink) -> Result<i32, ExecError> {
    loop {
        let (status, info) = engine.call("GET", format!("/exec/{id}/json"), None, &|| sink.cancelled())?;
        if status != 200 {
            return Err(failed("exec inspect", status, &info));
        }
        if info["Running"] != true {
            return Ok(info["ExitCode"].as_i64().unwrap_or(-1) as i32);
        }
        check(engine.deadline, sink)?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Kills the exec'd process tree. Docker reports host PIDs, `kill` runs inside the container and
/// needs namespaced ones; `/proc/<pid>/status` carries both.
fn kill(engine: &Engine, container: &str, id: &str) {
    let engine = Engine {
        policy: engine.policy,
        socket: engine.socket.clone(),
        deadline: Instant::now() + CLEANUP_BUDGET,
    };
    let Ok((_, info)) = engine.call("GET", format!("/exec/{id}/json"), None, &|| false) else {
        return;
    };
    let Some(root) = info["Pid"].as_u64().filter(|pid| *pid > 0 && info["Running"] == true) else {
        return;
    };
    let targets = process_tree(root as u32);
    if targets.is_empty() {
        tracing::warn!(pid = root, "toolbox process is not visible in /proc, cannot kill it");
        return;
    }
    let mut cmd = vec!["kill".to_string(), "-KILL".to_string()];
    cmd.extend(targets);
    let result = create_exec(&engine, container, json!({"Cmd": cmd}), &|| false).and_then(|kill_id| {
        let body = json!({"Detach": true, "Tty": false});
        engine.call("POST", format!("/exec/{kill_id}/start"), Some(body), &|| false)
    });
    if let Err(error) = result {
        tracing::warn!(%error, "could not kill toolbox process");
    }
}

/// Container-namespace PIDs of `root` and its descendants.
fn process_tree(root: u32) -> Vec<String> {
    let processes: Vec<(u32, u32, String)> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.ok()?.file_name().to_str()?.parse().ok()?;
            let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
            let field = |name: &str| status.lines().find_map(|l| l.strip_prefix(name));
            let parent = field("PPid:")?.trim().parse().ok()?;
            let inner = field("NSpid:")?.split_whitespace().last()?.to_string();
            Some((pid, parent, inner))
        })
        .collect();
    let mut tree = vec![root];
    let mut next = 0;
    while next < tree.len() {
        let parent = tree[next];
        tree.extend(processes.iter().filter(|p| p.1 == parent).map(|p| p.0));
        next += 1;
    }
    processes
        .into_iter()
        .filter(|p| tree.contains(&p.0))
        .map(|p| p.2)
        .collect()
}
