//! Interactive `exec` through the Engine API: create, start (hijacked connection), resize, inspect.

use crate::OsCli;
use crate::docker::{DockerApi, DockerCli, DockerError, DockerResult, DockerSocket};
use crate::exec::CommandExecutor;
use hyper::upgrade::Upgraded;
use hyper_util::rt::TokioIo;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf};
use tokio::sync::mpsc;

/// How long an exec may take to report its exit, or to die after a signal.
const SETTLE: Duration = Duration::from_secs(1);
const SETTLE_POLL: Duration = Duration::from_millis(20);

pub struct ContainerSocketStreamBuilder<'a> {
    pub(crate) cli: &'a DockerCli,
    pub(crate) container_id: String,
    pub(crate) cmd: Vec<String>,
    pub(crate) envs: Vec<(String, String)>,
    pub(crate) user: Option<String>,
    pub(crate) workdir: Option<String>,
    pub(crate) privileged: bool,
    pub(crate) tty: bool,
    pub(crate) attach_stdin: bool,
    pub(crate) attach_stdout: bool,
    pub(crate) attach_stderr: bool,
    pub(crate) rows: u16,
    pub(crate) cols: u16,
    pub(crate) socket: Option<DockerSocket>,
}

impl<'a> ContainerSocketStreamBuilder<'a> {
    pub fn new(cli: &'a DockerCli, container_id: impl Into<String>) -> Self {
        Self {
            cli,
            container_id: container_id.into(),
            cmd: vec!["/bin/sh".to_string()],
            envs: Vec::new(),
            user: None,
            workdir: None,
            privileged: false,
            tty: true,
            attach_stdin: true,
            attach_stdout: true,
            attach_stderr: true,
            rows: 24,
            cols: 80,
            socket: None,
        }
    }

    pub fn cmd(mut self, cmd: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.cmd = cmd.into_iter().map(Into::into).collect();
        self
    }

    pub fn user(mut self, user: impl Into<String>) -> Self {
        self.user = Some(user.into());
        self
    }

    pub fn workdir(mut self, workdir: impl Into<String>) -> Self {
        self.workdir = Some(workdir.into());
        self
    }

    pub fn privileged(mut self, enabled: bool) -> Self {
        self.privileged = enabled;
        self
    }

    pub fn interactive(mut self, enabled: bool) -> Self {
        self.attach_stdin = enabled;
        self
    }

    pub fn env(mut self, k: impl Into<String>, v: impl Into<String>) -> Self {
        self.envs.push((k.into(), v.into()));
        self
    }

    pub fn envs(mut self, envs: impl IntoIterator<Item = (String, String)>) -> Self {
        self.envs.extend(envs);
        self
    }

    pub fn tty(mut self, enabled: bool) -> Self {
        self.tty = enabled;
        self
    }

    pub fn size(mut self, cols: u16, rows: u16) -> Self {
        self.cols = cols;
        self.rows = rows;
        self
    }

    pub fn socket_path(self, path: impl Into<String>) -> Self {
        self.socket(DockerSocket::Unix(path.into()))
    }

    /// The daemon to talk to; the local one of `cli` when unset.
    pub fn socket(mut self, socket: DockerSocket) -> Self {
        self.socket = Some(socket);
        self
    }

    pub async fn connect(self) -> std::io::Result<ContainerSocketExecStream> {
        self.open().await.map_err(std::io::Error::other)
    }

    async fn open(self) -> DockerResult<ContainerSocketExecStream> {
        // The id becomes part of the request path.
        let named = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
        if !self.container_id.starts_with(|c: char| c.is_ascii_alphanumeric()) || !self.container_id.chars().all(named)
        {
            return Err(DockerError::Docker(format!(
                "invalid container name `{}`",
                self.container_id
            )));
        }
        let api = match self.socket {
            Some(socket) => DockerApi::over(socket),
            None => DockerApi::new(self.cli.api_socket_path()?),
        };

        let env: Vec<String> = self.envs.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
        let mut create = serde_json::json!({
            "AttachStdin": self.attach_stdin,
            "AttachStdout": self.attach_stdout,
            "AttachStderr": self.attach_stderr,
            "Tty": self.tty,
            "Cmd": self.cmd,
            "Env": env,
            "Privileged": self.privileged,
        });
        if let Some(user) = self.user {
            create["User"] = serde_json::json!(user);
        }
        if let Some(workdir) = self.workdir {
            create["WorkingDir"] = serde_json::json!(workdir);
        }
        let path = format!("/containers/{}/exec", self.container_id);
        let created = api.request("POST", &path, Some(create.to_string().into())).await?;
        let id = serde_json::from_slice::<serde_json::Value>(&created)?
            .get("Id")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| DockerError::Docker("Docker exec create returned no Id".into()))?
            .to_owned();

        let mut start = serde_json::json!({"Detach": false, "Tty": self.tty});
        if self.tty {
            start["ConsoleSize"] = serde_json::json!([self.rows, self.cols]);
        }
        let stream = api
            .upgrade(&format!("/exec/{id}/start"), start.to_string().into())
            .await?;
        let exec = ContainerExec { api, id };
        if self.tty {
            // Engines before API 1.42 ignore `ConsoleSize`.
            let _ = exec.resize(self.cols, self.rows).await;
        }

        let (reader, writer) = tokio::io::split(stream);
        Ok(ContainerSocketExecStream { reader, writer, exec })
    }
}

/// What a terminal sends to its exec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecInput {
    Data(Vec<u8>),
    Resize { cols: u16, rows: u16 },
}

/// What an exec sends back to its terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecEvent {
    Output(Vec<u8>),
    Exit(i32),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContainerExecState {
    pub running: bool,
    pub exit_code: Option<i32>,
    /// In the daemon host's pid namespace.
    pub pid: u32,
    pub container_id: String,
}

#[derive(Debug, Clone)]
pub struct ContainerExec {
    api: DockerApi,
    pub id: String,
}

impl ContainerExec {
    pub async fn resize(&self, cols: u16, rows: u16) -> DockerResult<()> {
        let path = format!("/exec/{}/resize?h={rows}&w={cols}", self.id);
        self.api.request("POST", &path, None).await.map(drop)
    }

    pub async fn state(&self) -> DockerResult<ContainerExecState> {
        let value: serde_json::Value = self.api.get_json(&format!("/exec/{}/json", self.id)).await?;
        Ok(ContainerExecState {
            running: value["Running"].as_bool().unwrap_or_default(),
            exit_code: value["ExitCode"].as_i64().and_then(|code| i32::try_from(code).ok()),
            pid: value["Pid"]
                .as_u64()
                .and_then(|pid| u32::try_from(pid).ok())
                .unwrap_or_default(),
            container_id: value["ContainerID"].as_str().unwrap_or_default().to_owned(),
        })
    }

    /// The state once the process has stopped, or the last one seen after [`SETTLE`].
    async fn settled(&self) -> DockerResult<ContainerExecState> {
        let deadline = tokio::time::Instant::now() + SETTLE;
        loop {
            let state = self.state().await?;
            if !state.running || tokio::time::Instant::now() >= deadline {
                return Ok(state);
            }
            tokio::time::sleep(SETTLE_POLL).await;
        }
    }

    /// Hangs up, then kills, a still-running exec. The Engine API cannot do this and leaves the
    /// process behind when the connection closes, so it is signalled through `host`, which must run
    /// on the daemon host with the right to signal it.
    pub async fn terminate(&self, host: &CommandExecutor) -> DockerResult<()> {
        let os = OsCli::new(host);
        let mut state = self.state().await?;
        for signal in ["HUP", "KILL"] {
            if !state.running || state.pid <= 1 {
                return Ok(());
            }
            // A pid seen from another namespace would name an unrelated process.
            let cgroup = os.file(format!("/proc/{}/cgroup", state.pid)).read().execute().await?;
            if state.container_id.is_empty() || !cgroup.stdout.contains(&state.container_id) {
                return Err(DockerError::Docker(format!(
                    "pid {} is not in the exec's container; not signalling it",
                    state.pid
                )));
            }
            os.process_api().signal_pid(state.pid.to_string(), signal).run().await?;
            state = self.settled().await?;
        }
        if state.running {
            return Err(DockerError::Docker(format!("exec {} survived SIGKILL", self.id)));
        }
        Ok(())
    }
}

pub struct ContainerSocketExecStream {
    pub reader: ReadHalf<TokioIo<Upgraded>>,
    pub writer: WriteHalf<TokioIo<Upgraded>>,
    pub exec: ContainerExec,
}

impl ContainerSocketExecStream {
    pub async fn resize(&self, width: u16, height: u16) -> DockerResult<()> {
        self.exec.resize(width, height).await
    }

    /// Runs a terminal until the process ends, or `input` or `events` is closed. In the latter cases
    /// the process is [terminated](ContainerExec::terminate) through `host`.
    pub async fn bridge(
        self,
        mut input: mpsc::Receiver<ExecInput>,
        events: mpsc::Sender<ExecEvent>,
        host: CommandExecutor,
    ) {
        let Self {
            mut reader,
            mut writer,
            exec,
        } = self;
        let output = async {
            let mut buffer = [0; 4096];
            loop {
                match reader.read(&mut buffer).await {
                    Ok(0) | Err(_) => return true,
                    Ok(read) => {
                        if events.send(ExecEvent::Output(buffer[..read].to_vec())).await.is_err() {
                            return false;
                        }
                    }
                }
            }
        };
        let feed = async {
            while let Some(message) = input.recv().await {
                match message {
                    // A failed write means the process is going away; `output` reports that.
                    ExecInput::Data(data) => drop(writer.write_all(&data).await),
                    ExecInput::Resize { cols, rows } => drop(exec.resize(cols, rows).await),
                }
            }
        };
        let ended = tokio::select! {
            ended = output => ended,
            () = feed => false,
            () = events.closed() => false,
        };
        if ended
            && let Ok(state) = exec.settled().await
            && !state.running
        {
            if let Some(code) = state.exit_code {
                let _ = events.send(ExecEvent::Exit(code)).await;
            }
            return;
        }
        if let Err(error) = exec.terminate(&host).await {
            tracing::warn!(exec = %exec.id, %error, "could not stop the container exec");
        }
    }
}

pub async fn resize_container_exec(socket_path: &str, exec_id: &str, width: u16, height: u16) -> std::io::Result<()> {
    let exec = ContainerExec {
        api: DockerApi::new(socket_path),
        id: exec_id.to_owned(),
    };
    exec.resize(width, height).await.map_err(std::io::Error::other)
}
