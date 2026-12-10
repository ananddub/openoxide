use super::toolbox::{self, Toolbox};
use agent_grpc::EXEC_ALLOWED_PROGRAMS;
use serde::Deserialize;
use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BIN_DIRS: [&str; 5] = ["/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];
// `docker system ...` stays out of the CLI list; anything the Engine API offers is reachable
// through the `unix_http` capability on the Docker socket instead.
const DOCKER_SUBCOMMANDS: [&str; 33] = [
    "ps",
    "run",
    "stop",
    "restart",
    "rm",
    "logs",
    "inspect",
    "network",
    "pull",
    "build",
    "stats",
    "compose",
    "exec",
    "images",
    "version",
    "info",
    "start",
    "kill",
    "pause",
    "unpause",
    "top",
    "port",
    "volume",
    "image",
    "container",
    "events",
    "tag",
    "create",
    "rename",
    "wait",
    "diff",
    "push",
    "login",
];
const GIT_SUBCOMMANDS: [&str; 6] = ["clone", "fetch", "checkout", "pull", "rev-parse", "init"];
const MAX_ARGS: usize = 128;
const MAX_ARG_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct Policy {
    /// `tee` may only write beneath these prefixes.
    pub tee_prefixes: Vec<PathBuf>,
    /// The `fs` capability (read, atomic write, list) is confined to these roots.
    pub fs_roots: Vec<PathBuf>,
    /// Unix sockets `unix_http` may talk to (the Docker Engine API lives on the first).
    pub unix_sockets: Vec<PathBuf>,
    /// Where allow-listed programs are looked up.
    pub bin_dirs: Vec<PathBuf>,
    /// When set, programs run inside this container instead of on the host.
    pub toolbox: Option<Toolbox>,
}

impl Default for Policy {
    fn default() -> Self {
        let roots: Vec<PathBuf> = vec!["/opt/openoxide".into(), "/var/lib/openoxide".into()];
        Self {
            tee_prefixes: roots.clone(),
            fs_roots: roots,
            unix_sockets: vec!["/var/run/docker.sock".into(), "/run/docker.sock".into()],
            bin_dirs: BIN_DIRS.iter().map(PathBuf::from).collect(),
            toolbox: None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ExecRequest {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub stdin: Option<String>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    /// Working directory; must resolve inside `Policy::fs_roots`.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Forward output as `emit_chunk` frames instead of buffering it (Invoke only).
    #[serde(default)]
    pub stream: bool,
}

#[derive(Debug)]
pub struct ExecOutput {
    pub exit: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

#[derive(Debug)]
pub enum ExecError {
    Denied(String),
    Timeout,
    Spawn(String),
    Limit,
    Cancelled,
}

impl std::fmt::Display for ExecError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Denied(m) => write!(f, "denied: {m}"),
            Self::Timeout => write!(f, "timeout"),
            Self::Spawn(m) => write!(f, "spawn: {m}"),
            Self::Limit => write!(f, "output limit exceeded"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

/// `path` must be absolute, free of `..`, and under a writable prefix; `strictly` also refuses the prefix itself.
fn inside_prefixes(policy: &Policy, program: &str, path: &str, strictly: bool) -> Result<(), ExecError> {
    let p = Path::new(path);
    let clean = p.is_absolute() && !p.components().any(|c| matches!(c, std::path::Component::ParentDir));
    let allowed = policy
        .tee_prefixes
        .iter()
        .any(|pre| p.starts_with(pre) && !(strictly && p == pre.as_path()));
    if clean && allowed {
        Ok(())
    } else {
        Err(ExecError::Denied(format!(
            "{program} path `{path}` is outside the allowed prefixes"
        )))
    }
}

pub fn validate(policy: &Policy, req: &ExecRequest) -> Result<PathBuf, ExecError> {
    let program = req.program.as_str();
    if !EXEC_ALLOWED_PROGRAMS.contains(&program) {
        return Err(ExecError::Denied(format!("program `{program}` is not allow-listed")));
    }
    if req.args.len() > MAX_ARGS || req.args.iter().map(|a| a.len() + 1).sum::<usize>() > MAX_ARG_BYTES {
        return Err(ExecError::Denied("too many or too long arguments".into()));
    }
    if req.args.iter().any(|a| a.contains('\0')) {
        return Err(ExecError::Denied("NUL in argument".into()));
    }
    let sub = match program {
        "git" => git_subcommand(policy, &req.args)?,
        _ => req.args.first().map(String::as_str).unwrap_or(""),
    };
    match program {
        "docker" if !DOCKER_SUBCOMMANDS.contains(&sub) => {
            return Err(ExecError::Denied(format!(
                "docker subcommand `{sub}` is not allow-listed"
            )));
        }
        "git" if !GIT_SUBCOMMANDS.contains(&sub) => {
            return Err(ExecError::Denied(format!("git subcommand `{sub}` is not allow-listed")));
        }
        "tee" => {
            for path in req.args.iter().filter(|a| !a.starts_with('-')) {
                inside_prefixes(policy, "tee", path, false)?;
            }
        }
        "tar" => match req.args.as_slice() {
            [flags, archive, c, dir] if ["-xf", "-xzf"].contains(&flags.as_str()) && c == "-C" => {
                inside_prefixes(policy, "tar", archive, false)?;
                inside_prefixes(policy, "tar", dir, false)?;
            }
            _ => {
                return Err(ExecError::Denied(
                    "tar only extracts: -xf|-xzf <archive> -C <dir>".into(),
                ));
            }
        },
        "unzip" => match req.args.as_slice() {
            [o, q, archive, d, dir] if o == "-o" && q == "-q" && d == "-d" => {
                inside_prefixes(policy, "unzip", archive, false)?;
                inside_prefixes(policy, "unzip", dir, false)?;
            }
            _ => {
                return Err(ExecError::Denied(
                    "unzip only extracts: -o -q <archive> -d <dir>".into(),
                ));
            }
        },
        "rm" => match req.args.as_slice() {
            [flags, path] if ["-f", "-rf"].contains(&flags.as_str()) => {
                inside_prefixes(policy, "rm", path, true)?;
            }
            _ => return Err(ExecError::Denied("rm only removes one path: -f|-rf <path>".into())),
        },
        _ => {}
    }
    if policy.toolbox.is_some() {
        // Resolved by the container's own PATH.
        return Ok(program.into());
    }
    policy
        .bin_dirs
        .iter()
        .map(|d| d.join(program))
        .find(|p| p.is_file())
        .ok_or_else(|| ExecError::Spawn(format!("`{program}` not found")))
}

/// The only global options accepted are the pair the panel uses to work in an existing checkout:
/// `-c safe.directory=<dir> -C <dir>`, with `<dir>` inside the allowed roots.
fn git_subcommand<'a>(policy: &Policy, args: &'a [String]) -> Result<&'a str, ExecError> {
    let first = args.first().map(String::as_str).unwrap_or("");
    if first != "-c" {
        return Ok(first);
    }
    let [_, config, change_dir, dir, sub, ..] = args else {
        return Err(ExecError::Denied("incomplete git repository options".into()));
    };
    if change_dir != "-C" || config.strip_prefix("safe.directory=") != Some(dir.as_str()) {
        return Err(ExecError::Denied(
            "git `-c` is only allowed as safe.directory for `-C`".into(),
        ));
    }
    if !is_inside(Path::new(dir), &policy.fs_roots) {
        return Err(ExecError::Denied(format!(
            "git directory `{dir}` is outside the allowed roots"
        )));
    }
    Ok(sub)
}

/// Lexically inside a root and, when the path exists, still inside it after resolving symlinks.
fn is_inside(path: &Path, roots: &[PathBuf]) -> bool {
    let clean = path.is_absolute() && !path.components().any(|c| matches!(c, std::path::Component::ParentDir));
    if !clean || !roots.iter().any(|root| path.starts_with(root)) {
        return false;
    }
    match path.canonicalize() {
        Ok(real) => roots
            .iter()
            .filter_map(|root| root.canonicalize().ok())
            .any(|root| real.starts_with(root)),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Which pipe a streamed chunk came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pipe {
    Stdout,
    Stderr,
}

/// Receives live output; returning `false` or `cancelled() == true` kills the process group.
pub trait Sink {
    fn chunk(&mut self, pipe: Pipe, data: &[u8]) -> bool;
    fn cancelled(&self) -> bool {
        false
    }
}

/// Kills the whole process group when dropped before the child was reaped, so a cancelled
/// or panicking caller can never leak a subprocess.
struct GroupGuard {
    pid: i32,
    child: std::process::Child,
}

impl Drop for GroupGuard {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            unsafe { libc::kill(-self.pid, libc::SIGKILL) };
            let _ = self.child.wait();
        }
    }
}

/// Runs an allow-listed program (no shell) and buffers its output, killing its process group
/// at the deadline.
pub fn run(policy: &Policy, req: &ExecRequest, timeout: Duration, max_output: usize) -> Result<ExecOutput, ExecError> {
    run_cancellable(policy, req, timeout, max_output, &|| false)
}

/// Like [`run`], also killing the process group once `cancelled` returns true.
pub fn run_cancellable(
    policy: &Policy,
    req: &ExecRequest,
    timeout: Duration,
    max_output: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<ExecOutput, ExecError> {
    struct Buffer<'a> {
        cancelled: &'a dyn Fn() -> bool,
        out: Vec<u8>,
        err: Vec<u8>,
        max: usize,
        over: bool,
    }
    impl Sink for Buffer<'_> {
        fn cancelled(&self) -> bool {
            (self.cancelled)()
        }
        fn chunk(&mut self, pipe: Pipe, data: &[u8]) -> bool {
            let (buf, other) = match pipe {
                Pipe::Stdout => (&mut self.out, self.err.len()),
                Pipe::Stderr => (&mut self.err, self.out.len()),
            };
            if buf.len() + other + data.len() > self.max {
                self.over = true;
                return false;
            }
            buf.extend_from_slice(data);
            true
        }
    }
    let mut buffer = Buffer {
        cancelled,
        out: Vec::new(),
        err: Vec::new(),
        max: max_output,
        over: false,
    };
    let result = run_streaming(policy, req, timeout, &mut buffer);
    if buffer.over {
        return Err(ExecError::Limit);
    }
    let exit = result?;
    Ok(ExecOutput {
        exit,
        stdout: buffer.out,
        stderr: buffer.err,
    })
}

/// Like [`run`] but forwards output as it arrives. The pipes are drained through a bounded
/// channel, so a slow sink back-pressures the child instead of growing memory.
pub fn run_streaming(
    policy: &Policy,
    req: &ExecRequest,
    timeout: Duration,
    sink: &mut dyn Sink,
) -> Result<i32, ExecError> {
    let path = validate(policy, req)?;
    let mut cwd_path = None;
    if let Some(cwd) = &req.cwd {
        let real = Path::new(cwd)
            .canonicalize()
            .map_err(|e| ExecError::Denied(format!("cwd `{cwd}`: {e}")))?;
        let inside = policy
            .fs_roots
            .iter()
            .filter_map(|r| r.canonicalize().ok())
            .any(|r| real.starts_with(r));
        if !inside {
            return Err(ExecError::Denied(format!("cwd `{cwd}` is outside the allowed roots")));
        }
        cwd_path = Some(real);
    }
    if let Some(toolbox) = &policy.toolbox {
        return toolbox::run(policy, toolbox, req, cwd_path.as_deref(), timeout, sink);
    }
    let mut cmd = Command::new(path);
    if let Some(real) = cwd_path {
        cmd.current_dir(real);
    }
    cmd.args(&req.args)
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("GIT_TERMINAL_PROMPT", "0")
        .process_group(0);
    for key in ["HOME", "DOCKER_HOST", "DOCKER_CONFIG"] {
        if let Ok(v) = std::env::var(key) {
            cmd.env(key, v);
        }
    }
    cmd.stdin(if req.stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| ExecError::Spawn(e.to_string()))?;
    let pid = child.id() as i32;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().expect("piped");
    let stderr = child.stderr.take().expect("piped");
    let mut guard = GroupGuard { pid, child };

    if let (Some(data), Some(mut stdin)) = (req.stdin.clone(), stdin) {
        std::thread::spawn(move || {
            let _ = stdin.write_all(data.as_bytes());
        });
    }

    let (tx, rx) = std::sync::mpsc::sync_channel::<(Pipe, Vec<u8>)>(8);
    let pump = |mut r: Box<dyn Read + Send>, pipe: Pipe, tx: std::sync::mpsc::SyncSender<(Pipe, Vec<u8>)>| {
        std::thread::spawn(move || {
            let mut buf = [0u8; 16 * 1024];
            while let Ok(n) = r.read(&mut buf) {
                if n == 0 || tx.send((pipe, buf[..n].to_vec())).is_err() {
                    break;
                }
            }
        })
    };
    let readers = [
        pump(Box::new(stdout), Pipe::Stdout, tx.clone()),
        pump(Box::new(stderr), Pipe::Stderr, tx),
    ];

    let deadline = Instant::now() + timeout;
    let mut status = None;
    let outcome = loop {
        match rx.recv_timeout(Duration::from_millis(5)) {
            Ok((pipe, data)) => {
                if !sink.chunk(pipe, &data) {
                    break Err(ExecError::Limit);
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                // Both pipes closed: the child is finishing; wait for the exit status.
                loop {
                    match guard.child.try_wait() {
                        Ok(Some(s)) => {
                            status = Some(s);
                            break;
                        }
                        Ok(None) if sink.cancelled() => break,
                        Ok(None) if Instant::now() >= deadline => break,
                        Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                        Err(e) => return Err(ExecError::Spawn(e.to_string())),
                    }
                }
                break if status.is_some() {
                    Ok(())
                } else if sink.cancelled() {
                    Err(ExecError::Cancelled)
                } else {
                    Err(ExecError::Timeout)
                };
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        }
        if sink.cancelled() {
            break Err(ExecError::Cancelled);
        }
        if Instant::now() >= deadline {
            break Err(ExecError::Timeout);
        }
    };
    if let Err(e) = outcome {
        // Dropping the guard kills the group; closing the pipes releases the readers.
        drop(guard);
        drop(rx);
        for r in readers {
            let _ = r.join();
        }
        return Err(e);
    }
    drop(rx);
    for r in readers {
        let _ = r.join();
    }
    Ok(status.and_then(|s| s.code()).unwrap_or(-1))
}
