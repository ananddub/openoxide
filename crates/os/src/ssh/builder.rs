use crate::exec::script::{IntoCommand, shell_single_quote};
use crate::exec::{SshAuth, SshHostKey};
use crate::ssh::agent::SshAgentSession;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use tempfile::TempPath;
use tokio::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TtyMode {
    NoTty,     // -T
    NormalTty, // -t
    ForceTty,  // -tt
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrictHostKeyChecking {
    Yes,
    No,
    AcceptNew,
    Ask,
}

pub struct SshCommand {
    pub command: Command,
    /// Kept alive for as long as the command runs.
    ///
    /// A `KeyPair` auth holds a private ssh-agent here; the key lives only in
    /// that agent's memory and the agent is killed when this drops. Other auth
    /// modes leave it `None`.
    pub agent_session: Option<SshAgentSession>,
    pub temp_askpass_file: Option<TempPath>,
}

pub struct SshBuilder {
    // Core parameters (Required)
    host: String,
    username: String,
    auth: SshAuth,
    host_key: SshHostKey,

    // Core options (Default-enabled, editable)
    multiplexing_enabled: bool,
    control_path: Option<PathBuf>,
    control_persist: String,

    // Optional parameters (Chainable)
    port: Option<u16>,
    tty: Option<TtyMode>,
    strict_host_key: Option<StrictHostKeyChecking>,
    known_hosts_file: Option<PathBuf>,
    known_hosts_command: Option<String>,
    connect_timeout: Option<u32>,
    server_alive_interval: Option<u32>,
    server_alive_count_max: Option<u32>,
    compression: Option<bool>,
    quiet: Option<bool>,
    verbosity: Option<u8>,
    config_file: Option<PathBuf>,
    ipv4_only: Option<bool>,
    ipv6_only: Option<bool>,
    local_forwards: Vec<String>,
    remote_forwards: Vec<String>,
    dynamic_forwards: Vec<String>,
    custom_options: Vec<(String, String)>,
}

fn quote(value: &str) -> String {
    if value.is_empty() {
        return "''".into();
    }
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Directories tried, in order, when writing a secret `ssh` has to read from a
/// path. The first two are tmpfs on Linux, so the bytes stay in RAM and never
/// reach persistent storage; `None` falls back to the OS temp dir.
///
/// `ssh` cannot take a key on stdin or an inherited fd — it re-opens the path
/// and sanitises inherited descriptors at startup, so an anonymous `memfd`
/// passed as `/proc/self/fd/N` is unreadable by the time it parses `-i`. A
/// RAM-backed file is therefore the closest we can get to never touching disk.
const RAM_DIRS: [Option<&str>; 3] = [Some("/dev/shm"), Some("/run/user"), None];

/// Writes `contents` to a short-lived file, preferring RAM-backed storage.
///
/// The file is created with `mode` from the outset rather than being chmod'ed
/// afterwards, so there is no window where it is world-readable.
fn write_secret(prefix: &str, contents: &[u8], _mode: u32) -> Result<TempPath, std::io::Error> {
    let mut last_error = None;

    for dir in RAM_DIRS {
        let mut builder = tempfile::Builder::new();
        builder.prefix(prefix);
        #[cfg(unix)]
        builder.permissions(<std::fs::Permissions as std::os::unix::fs::PermissionsExt>::from_mode(mode));

        let attempt = match dir {
            Some(dir) if std::path::Path::new(dir).is_dir() => builder.tempfile_in(dir),
            Some(_) => continue,
            None => builder.tempfile(),
        };

        match attempt {
            Ok(mut file) => {
                file.write_all(contents)?;
                file.as_file().sync_all()?;
                return Ok(file.into_temp_path());
            }
            // A read-only or missing RAM dir is expected on some hosts; try the
            // next candidate rather than failing the connection.
            Err(error) => last_error = Some(error),
        }
    }

    Err(last_error.unwrap_or_else(|| std::io::Error::other("no writable directory available for ssh secret")))
}

impl SshBuilder {
    pub fn new(host: String, username: String, auth: SshAuth, host_key: SshHostKey) -> Self {
        Self {
            host,
            username,
            auth,
            host_key,
            multiplexing_enabled: true,
            control_path: None,
            control_persist: "10m".to_string(),
            port: None,
            tty: None,
            strict_host_key: None,
            known_hosts_file: None,
            known_hosts_command: None,
            connect_timeout: Some(10),
            server_alive_interval: None,
            server_alive_count_max: None,
            compression: None,
            quiet: None,
            verbosity: None,
            config_file: None,
            ipv4_only: None,
            ipv6_only: None,
            local_forwards: Vec::new(),
            remote_forwards: Vec::new(),
            dynamic_forwards: Vec::new(),
            custom_options: Vec::new(),
        }
    }

    pub fn port(mut self, port: u16) -> Self {
        self.port = Some(port);
        self
    }

    pub fn disable_multiplexing(mut self) -> Self {
        self.multiplexing_enabled = false;
        self
    }

    pub fn control_multiplexing(mut self, path: PathBuf, persist_duration: impl Into<String>) -> Self {
        self.multiplexing_enabled = true;
        self.control_path = Some(path);
        self.control_persist = persist_duration.into();
        self
    }

    pub fn tty(mut self, mode: TtyMode) -> Self {
        self.tty = Some(mode);
        self
    }

    pub fn strict_host_key_checking(mut self, checking: StrictHostKeyChecking) -> Self {
        self.strict_host_key = Some(checking);
        self
    }

    pub fn user_known_hosts_file(mut self, path: PathBuf) -> Self {
        self.known_hosts_file = Some(path);
        self
    }

    pub fn known_hosts_command(mut self, cmd: impl Into<String>) -> Self {
        self.known_hosts_command = Some(cmd.into());
        self
    }

    pub fn connect_timeout(mut self, seconds: u32) -> Self {
        self.connect_timeout = Some(seconds);
        self
    }

    pub fn server_alive_interval(mut self, seconds: u32) -> Self {
        self.server_alive_interval = Some(seconds);
        self
    }

    pub fn server_alive_count_max(mut self, count: u32) -> Self {
        self.server_alive_count_max = Some(count);
        self
    }

    pub fn compression(mut self, enabled: bool) -> Self {
        self.compression = Some(enabled);
        self
    }

    pub fn quiet(mut self, enabled: bool) -> Self {
        self.quiet = Some(enabled);
        self
    }

    pub fn verbose(mut self, level: u8) -> Self {
        self.verbosity = Some(level);
        self
    }

    pub fn config_file(mut self, path: PathBuf) -> Self {
        self.config_file = Some(path);
        self
    }

    pub fn ipv4_only(mut self) -> Self {
        self.ipv4_only = Some(true);
        self.ipv6_only = None;
        self
    }

    pub fn ipv6_only(mut self) -> Self {
        self.ipv6_only = Some(true);
        self.ipv4_only = None;
        self
    }

    pub fn local_forward(mut self, forward_spec: impl Into<String>) -> Self {
        self.local_forwards.push(forward_spec.into());
        self
    }

    pub fn remote_forward(mut self, forward_spec: impl Into<String>) -> Self {
        self.remote_forwards.push(forward_spec.into());
        self
    }

    pub fn dynamic_forward(mut self, forward_spec: impl Into<String>) -> Self {
        self.dynamic_forwards.push(forward_spec.into());
        self
    }

    pub fn option(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.custom_options.push((key.into(), value.into()));
        self
    }

    fn push_option(args: &mut Vec<String>, key: &str, value: &str) {
        args.push("-o".to_string());
        args.push(format!("{}={}", key, value));
    }

    /// Builds the ssh argument list.
    ///
    /// Async because a `KeyPair` auth starts a private ssh-agent and loads the
    /// key into it. The returned session must be held for as long as the
    /// command runs — dropping it kills the agent.
    pub async fn build_args(
        &self,
    ) -> Result<(Vec<String>, Option<SshAgentSession>, Option<TempPath>, Option<PathBuf>), std::io::Error> {
        if self.quiet == Some(true) && self.verbosity.is_some() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "Quiet (-q) and Verbose (-v) options are mutually exclusive.",
            ));
        }

        let mut args = Vec::new();
        let mut agent_session = None;
        let mut temp_askpass_file = None;
        let mut agent_socket_path = None;

        if let Some(port) = self.port {
            args.push("-p".to_string());
            args.push(port.to_string());
        }

        if matches!(self.auth, SshAuth::Password(_)) {
            Self::push_option(&mut args, "BatchMode", "no");
        } else {
            Self::push_option(&mut args, "BatchMode", "yes");
        }

        let is_insecure = matches!(self.host_key, SshHostKey::InsecureAcceptAny);

        if let Some(cmd) = &self.known_hosts_command {
            Self::push_option(&mut args, "KnownHostsCommand", cmd);
        } else if let Some(checking) = &self.strict_host_key {
            let val = match checking {
                StrictHostKeyChecking::Yes => "yes",
                StrictHostKeyChecking::No => "no",
                StrictHostKeyChecking::AcceptNew => "accept-new",
                StrictHostKeyChecking::Ask => "ask",
            };
            Self::push_option(&mut args, "StrictHostKeyChecking", val);
        } else {
            match &self.host_key {
                SshHostKey::InsecureAcceptAny => {
                    Self::push_option(&mut args, "StrictHostKeyChecking", "no");
                    Self::push_option(&mut args, "UserKnownHostsFile", "/dev/null");
                }
                SshHostKey::PinnedSha256(fingerprint) => {
                    Self::push_option(&mut args, "StrictHostKeyChecking", "yes");

                    let fp_str = fingerprint.as_str();
                    let sha256_fp = format!("SHA256:{}", fingerprint);
                    let sha256_str = sha256_fp.as_str();
                    let check_script = sh_macros::sh!(if cmd("[", "$2", "=", fp_str, "]")
                        || cmd("[", "$2", "=", sha256_str, "]")
                    {
                        cmd("echo", "$1", "$3", "$4");
                    })
                    .build_str();
                    let cmd = format!("/bin/sh -c {} -- %H %f %t %K", shell_single_quote(&check_script));
                    Self::push_option(&mut args, "KnownHostsCommand", &cmd);
                }
            }
        }

        if !is_insecure {
            if let Some(path) = &self.known_hosts_file {
                Self::push_option(&mut args, "UserKnownHostsFile", &path.to_string_lossy());
            }
        } else if self.known_hosts_file.is_some() {
            tracing::warn!("UserKnownHostsFile is ignored because InsecureAcceptAny host key policy is active.");
        }

        if let Some(timeout) = self.connect_timeout {
            Self::push_option(&mut args, "ConnectTimeout", &timeout.to_string());
        }
        if let Some(interval) = self.server_alive_interval {
            Self::push_option(&mut args, "ServerAliveInterval", &interval.to_string());
        }
        if let Some(max_count) = self.server_alive_count_max {
            Self::push_option(&mut args, "ServerAliveCountMax", &max_count.to_string());
        }

        if self.multiplexing_enabled {
            Self::push_option(&mut args, "ControlMaster", "auto");

            let resolved_path = match &self.control_path {
                Some(path) => path.clone(),
                None => {
                    let mut hasher = DefaultHasher::new();
                    self.host.hash(&mut hasher);
                    self.username.hash(&mut hasher);
                    self.port.unwrap_or(22).hash(&mut hasher);
                    let hash_val = hasher.finish();
                    PathBuf::from(format!("/tmp/openoxide-ssh-{:x}", hash_val))
                }
            };
            Self::push_option(&mut args, "ControlPath", &resolved_path.to_string_lossy());
            Self::push_option(&mut args, "ControlPersist", &self.control_persist);
        }

        if let Some(comp) = self.compression {
            Self::push_option(&mut args, "Compression", if comp { "yes" } else { "no" });
        }

        if let Some(q) = self.quiet
            && q
        {
            args.push("-q".to_string());
        }

        if let Some(v) = self.verbosity {
            match v {
                1 => args.push("-v".to_string()),
                2 => args.push("-vv".to_string()),
                3 => args.push("-vvv".to_string()),
                _ => {}
            }
        }

        if let Some(path) = &self.config_file {
            args.push("-F".to_string());
            args.push(path.to_string_lossy().to_string());
        }

        if Some(true) == self.ipv4_only {
            args.push("-4".to_string());
        }
        if Some(true) == self.ipv6_only {
            args.push("-6".to_string());
        }

        if let Some(tty_mode) = &self.tty {
            match tty_mode {
                TtyMode::NoTty => args.push("-T".to_string()),
                TtyMode::NormalTty => args.push("-t".to_string()),
                TtyMode::ForceTty => args.push("-tt".to_string()),
            }
        }

        for spec in &self.local_forwards {
            args.push("-L".to_string());
            args.push(spec.clone());
        }
        for spec in &self.remote_forwards {
            args.push("-R".to_string());
            args.push(spec.clone());
        }
        for spec in &self.dynamic_forwards {
            args.push("-D".to_string());
            args.push(spec.clone());
        }

        match &self.auth {
            SshAuth::KeyPair { private_key, .. } => {
                // The key goes into a private ssh-agent rather than a file on
                // disk: it is piped to ssh-add over stdin, mlocked so it cannot
                // be swapped out, and zeroized afterwards. Nothing is written
                // to any filesystem, RAM-backed or not.
                let session = SshAgentSession::start_and_add_key(private_key)
                    .await
                    .map_err(std::io::Error::other)?;

                // The process receives only this session's SSH_AUTH_SOCK. Disable
                // OpenSSH's default identity files while still allowing it to
                // enumerate the key loaded in the isolated agent.
                Self::push_option(&mut args, "IdentityFile", "none");
                Self::push_option(&mut args, "IdentitiesOnly", "no");
                Self::push_option(&mut args, "PubkeyAuthentication", "yes");
                Self::push_option(&mut args, "PreferredAuthentications", "publickey");

                agent_socket_path = Some(session.socket_path.clone());
                agent_session = Some(session);
            }
            SshAuth::KeyFile(path) => {
                Self::push_option(&mut args, "IdentitiesOnly", "yes");
                Self::push_option(&mut args, "PubkeyAuthentication", "yes");
                Self::push_option(
                    &mut args,
                    "PreferredAuthentications",
                    "publickey,keyboard-interactive,password",
                );
                #[cfg(unix)]
                {
                    let metadata = std::fs::metadata(path)?;
                    let mode = metadata.permissions().mode();
                    if mode & 0o077 != 0 {
                        return Err(std::io::Error::new(
                            std::io::ErrorKind::InvalidInput,
                            format!(
                                "Insecure private key file permissions: {:o}. Must be 0600 (owner read/write only).",
                                mode & 0o777
                            ),
                        ));
                    }
                }
                args.push("-i".to_string());
                args.push(path.to_string_lossy().to_string());
            }
            SshAuth::Agent => {
                Self::push_option(&mut args, "IdentitiesOnly", "no");
            }
            SshAuth::AgentWithSocket(socket) => {
                Self::push_option(&mut args, "IdentitiesOnly", "no");
                Self::push_option(&mut args, "PubkeyAuthentication", "yes");
                Self::push_option(
                    &mut args,
                    "PreferredAuthentications",
                    "publickey,keyboard-interactive,password",
                );
                agent_socket_path = Some(socket.clone());
            }
            SshAuth::Password(password) => {
                // The askpass script holds the password in plaintext, so it is
                // written to RAM-backed storage for the same reason as the key.
                let script = format!("#!/bin/sh\necho {}\n", quote(password));
                let temp_file = write_secret("openoxide-ssh-askpass-", script.as_bytes(), 0o700)?;

                temp_askpass_file = Some(temp_file);
            }
        }

        for (k, v) in &self.custom_options {
            Self::push_option(&mut args, k, v);
        }

        args.push(format!("{}@{}", self.username, self.host));

        Ok((args, agent_session, temp_askpass_file, agent_socket_path))
    }

    pub async fn build_command(&self, program: &str, program_args: &[String]) -> Result<SshCommand, std::io::Error> {
        let (mut args, agent_session, temp_askpass, agent_socket) = self.build_args().await?;

        let quoted_cmd = std::iter::once(program.to_string())
            .chain(program_args.iter().cloned())
            .map(|a| quote(&a))
            .collect::<Vec<_>>()
            .join(" ");

        args.push(quoted_cmd);

        let mut command = Command::new("ssh");
        command.args(args);

        if let Some(socket) = agent_socket {
            command.env("SSH_AUTH_SOCK", socket);
        }

        if let Some(ref askpass) = temp_askpass {
            command.env("SSH_ASKPASS", askpass.as_os_str());
            command.env("SSH_ASKPASS_REQUIRE", "force");
            command.env("DISPLAY", ":0");
        }

        Ok(SshCommand {
            command,
            agent_session,
            temp_askpass_file: temp_askpass,
        })
    }
}

#[cfg(test)]
#[path = "builder_test.rs"]
mod tests;
