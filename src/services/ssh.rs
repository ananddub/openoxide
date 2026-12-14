use std::time::Duration;

use os::OsCli;
use os::exec::script::IntoCommand;
use os::exec::script::dsl::OutputTarget;
use os::exec::{CommandExecutor, ExecStreamEvent, LocalExecutor, RemoteExecutor, SshAuth, SshHostKey};
use os::file::FileMode;
use os::ssh::{capture_host_key, connect_russh, execute_russh_cmd, execute_russh_cmd_stream};
use sh_macros::sh;
use tokio::sync::mpsc;

use crate::config::timeouts::Timeouts;
use crate::models::{Server, ServerTransport, SshKey};
use crate::services::agent;
use crate::services::ssh_agent::{self, emit_log};

pub struct ServerProbe {
    pub via: &'static str,
    pub host_fingerprint: Option<String>,
    pub os_info: String,
    pub docker_version: Option<String>,
    pub agent_version: Option<String>,
    pub fallback_reason: Option<String>,
}

pub fn build_auth(key: &SshKey) -> SshAuth {
    SshAuth::KeyPair {
        private_key: key.private_key_encrypted.to_string(),
        public_key: Some(key.public_key.clone()),
        passphrase: None,
    }
}

pub async fn remote_executor_for(server: &Server, key: &SshKey) -> Result<CommandExecutor, String> {
    let port = u16::try_from(server.port).map_err(|_| "Invalid SSH port".to_string())?;
    let timeout = Duration::from_secs(15);

    let fingerprint = match &server.host_fingerprint {
        Some(fp) if !fp.is_empty() => fp.clone(),
        _ => {
            capture_host_key(&server.host, port, timeout)
                .await
                .map_err(|e| format!("Host key capture failed: {e}"))?
                .fingerprint
        }
    };

    let auth = build_auth(key);
    let host_key = SshHostKey::PinnedSha256(fingerprint);
    let mut executor = RemoteExecutor::new(&server.host, port, &server.username, auth, host_key);
    if server.needs_sudo() {
        executor = executor.with_sudo();
    }
    Ok(CommandExecutor::Remote(Box::new(executor)))
}

pub async fn bootstrap_ssh_key(
    host: &str,
    port: i32,
    username: &str,
    password: &str,
    public_key: &str,
) -> Result<String, String> {
    let port = u16::try_from(port).map_err(|_| "Invalid SSH port".to_string())?;
    let timeout = Duration::from_secs(10);

    let fingerprint = capture_host_key(host, port, timeout)
        .await
        .map_err(|e| format!("Host key capture failed: {e}"))?
        .fingerprint;

    let auth = SshAuth::Password(password.to_string());
    let host_key = SshHostKey::PinnedSha256(fingerprint.clone());
    let session = connect_russh(host, port, username, &auth, &host_key, timeout)
        .await
        .map_err(|e| format!("Password SSH login failed: {e}"))?;

    let cmd_str = shell_command(&authorize_key_script(public_key.trim()), false);

    let (exit_code, _, stderr) = execute_russh_cmd(&session, &cmd_str)
        .await
        .map_err(|e| format!("Failed to install SSH key: {e}"))?;

    if exit_code != 0 {
        let err = String::from_utf8_lossy(&stderr);
        return Err(format!("Key install exited with {exit_code}: {err}"));
    }

    Ok(fingerprint)
}

/// Wraps `script` for the remote login shell, which is not necessarily POSIX.
pub(super) fn shell_command(script: &str, sudo: bool) -> String {
    let command = if sudo {
        sh! { cmd("sudo", "-n", "sh", "-c", rust!(script)); }
    } else {
        sh! { cmd("sh", "-c", rust!(script)); }
    };
    command.build_str()
}

fn authorize_key_script(public_key: &str) -> String {
    const SSH_DIR: &str = "$HOME/.ssh";
    const AUTHORIZED_KEYS: &str = "$HOME/.ssh/authorized_keys";
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&executor);
    let line = format!("{public_key}\n");

    sh! {
        ir!(cli.dir(SSH_DIR).create());
        ir!(cli.file(SSH_DIR).chmod(FileMode::OwnerReadWriteExecute));
        if !raw!(cli.file(AUTHORIZED_KEYS).contains_line(public_key))
            .stderr(OutputTarget::Null)
        {
            ir!(cli.file(AUTHORIZED_KEYS).append(line.as_str()));
        }
        ir!(cli.file(AUTHORIZED_KEYS).chmod(FileMode::OwnerReadWrite));
    }
    .build_str()
}

fn probe_via_agent(server: &Server) -> ServerProbe {
    ServerProbe {
        via: "agent",
        host_fingerprint: server.host_fingerprint.clone(),
        os_info: server.os_info.clone().unwrap_or_else(|| "agent".to_string()),
        docker_version: server.docker_version.clone(),
        agent_version: server.agent_version.clone(),
        fallback_reason: None,
    }
}

pub async fn probe_raw_ssh(
    host: &str,
    port: i32,
    username: &str,
    key: &SshKey,
    host_fingerprint: Option<&str>,
) -> Result<ServerProbe, String> {
    let port = u16::try_from(port).map_err(|_| "Invalid SSH port".to_string())?;
    let timeout = Duration::from_secs(10);

    let fingerprint = match host_fingerprint {
        Some(fp) if !fp.is_empty() => fp.to_string(),
        _ => {
            capture_host_key(host, port, timeout)
                .await
                .map_err(|e| format!("Host key capture failed: {e}"))?
                .fingerprint
        }
    };

    let auth = build_auth(key);
    let host_key = SshHostKey::PinnedSha256(fingerprint.clone());
    let session = connect_russh(host, port, username, &auth, &host_key, timeout)
        .await
        .map_err(|e| format!("SSH connection failed: {e}"))?;

    let dummy_exec = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&dummy_exec);
    let steps = sh! {
        ir!(cli.system().distribution());
        if raw!(cli.has_command("docker")) {
            ir!(cli.system().tool_version("docker"));
        } else {
            echo("none");
        }
    };
    let probe_script = shell_command(&steps.build_str(), false);

    let (exit_code, stdout, stderr) = execute_russh_cmd(&session, &probe_script)
        .await
        .map_err(|e| format!("Remote command failed: {e}"))?;

    if exit_code != 0 {
        let err = String::from_utf8_lossy(&stderr);
        return Err(format!("Probe exited with {exit_code}: {err}"));
    }

    let (os_info, docker_version) = parse_probe(&String::from_utf8_lossy(&stdout));

    Ok(ServerProbe {
        via: "ssh",
        host_fingerprint: Some(fingerprint),
        os_info,
        docker_version,
        agent_version: None,
        fallback_reason: None,
    })
}

/// Reads `/etc/os-release` followed by the Docker version (or `none`) on the last line.
fn parse_probe(output: &str) -> (String, Option<String>) {
    let os_info = output
        .lines()
        .find_map(|line| line.trim().strip_prefix("PRETTY_NAME="))
        .map_or("unknown", |name| name.trim_matches(['"', '\'']))
        .to_string();
    let docker_version = output
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty())
        .filter(|line| *line != "none")
        .map(str::to_string);

    (os_info, docker_version)
}

async fn probe_via_ssh(server: &Server, key: &SshKey) -> Result<ServerProbe, String> {
    probe_raw_ssh(
        &server.host,
        server.port,
        &server.username,
        key,
        server.host_fingerprint.as_deref(),
    )
    .await
}

pub async fn setup_server_stream(
    server: &Server,
    key: &SshKey,
    stream_tx: Option<mpsc::Sender<ExecStreamEvent>>,
) -> Result<ServerProbe, String> {
    let port = u16::try_from(server.port).map_err(|_| "Invalid SSH port".to_string())?;
    let timeout = Duration::from_secs(15);

    emit_log(
        stream_tx.as_ref(),
        &format!("==> Connecting to {}@{}:{}...\n", server.username, server.host, port),
    )
    .await;

    let fingerprint = match &server.host_fingerprint {
        Some(fp) if !fp.is_empty() => fp.clone(),
        _ => {
            capture_host_key(&server.host, port, timeout)
                .await
                .map_err(|e| format!("Host key capture failed: {e}"))?
                .fingerprint
        }
    };

    let auth = build_auth(key);
    let host_key = SshHostKey::PinnedSha256(fingerprint.clone());
    let session = connect_russh(&server.host, port, &server.username, &auth, &host_key, timeout)
        .await
        .map_err(|e| format!("SSH connection failed: {e}"))?;

    let dummy_exec = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&dummy_exec);

    let steps = sh! {
        echo("==> Checking prerequisites (curl, ca-certificates, git, ssh)...");
        if !raw!(cli.has_command("curl")) {
            ir!(cli.package("ca-certificates").install().update(true).yes(true));
            ir!(cli.package("curl").install().yes(true));
        }
        if !raw!(cli.has_command("git")) {
            ir!(cli.package("git").install().update(true).yes(true));
        }
        if !raw!(cli.has_command("ssh")) {
            if raw!(cli.has_command("dnf")) {
                ir!(cli.package("openssh-clients").install().yes(true));
            } else if raw!(cli.has_command("yum")) {
                ir!(cli.package("openssh-clients").install().yes(true));
            } else {
                ir!(cli.package("openssh-client").install().update(true).yes(true));
            }
        }

        if !raw!(cli.has_command("rclone")) {
            echo("==> Installing rclone for backups...");
            if !raw!(cli.package("rclone").install().update(true).yes(true)) {
                echo("==> Warning: rclone could not be installed; backups will not run on this server.");
            }
        }

        echo("==> Checking Docker installation...");
        if !raw!(cli.has_command("docker")) {
            echo("==> Installing Docker via https://get.docker.com...");
            ir!(cli.shell_installer("https://get.docker.com"));
            echo("==> Enabling & starting Docker service...");
            if raw!(cli.has_command("systemctl")) {
                ir!(cli.service("docker").enable().now());
            }
        } else {
            echo("==> Docker already installed.");
        }

        echo("==> Verifying OS & Docker...");
        ir!(cli.system().distribution());
        if raw!(cli.has_command("docker")) {
            ir!(cli.system().tool_version("docker"));
        } else {
            echo("none");
        }
    };

    let mut steps = steps.build_str();
    if server.needs_sudo() {
        steps.push('\n');
        steps.push_str(&join_docker_group_script(&server.username));
    }
    let script = shell_command(&format!("set -e\n{steps}"), server.needs_sudo());

    let limit = laravel::config().section::<Timeouts>().ssh_setup();
    let (exit_code, stdout, stderr) = tokio::time::timeout(
        limit,
        execute_russh_cmd_stream(&session, &script, b"", stream_tx.as_ref()),
    )
    .await
    .map_err(|_| format!("Server setup timed out after {}s.", limit.as_secs()))?
    .map_err(|e| format!("Setup command failed: {e}"))?;

    if exit_code != 0 {
        let err = String::from_utf8_lossy(&stderr);
        return Err(format!("Setup exited with {exit_code}: {err}"));
    }

    let agent_version = install_agent_or_log(&session, server, stream_tx.as_ref()).await;

    let (os_info, docker_version) = parse_probe(&String::from_utf8_lossy(&stdout));

    Ok(ServerProbe {
        via: "ssh",
        host_fingerprint: Some(fingerprint),
        os_info,
        docker_version,
        agent_version,
        fallback_reason: None,
    })
}

/// Terminals and the Docker socket forward run as the SSH user itself, without sudo.
fn join_docker_group_script(username: &str) -> String {
    let executor = CommandExecutor::Local(LocalExecutor::new());
    let cli = OsCli::new(&executor);
    sh! {
        if !raw!(cli.system().add_user_to_group(username, "docker")) {
            echo("==> Warning: could not add the SSH user to the docker group; container terminals will not work.");
        }
    }
    .build_str()
}

async fn install_agent_or_log(
    session: &os::ssh::RusshSession,
    server: &Server,
    stream_tx: Option<&mpsc::Sender<ExecStreamEvent>>,
) -> Option<String> {
    let deadline = tokio::time::Instant::now() + laravel::config().section::<Timeouts>().agent_install();
    match ssh_agent::install_until(session, server, stream_tx, Some(deadline)).await {
        Ok(installed) => {
            emit_log(
                stream_tx,
                &format!("==> Agent {} ({}) installed.\n", installed.version, installed.arch),
            )
            .await;
            Some(installed.version)
        }
        Err(err) => {
            emit_log(
                stream_tx,
                &format!("==> Agent install skipped: {err}. SSH remains the transport.\n"),
            )
            .await;
            None
        }
    }
}

pub async fn probe_server(server: &Server, key: Option<&SshKey>) -> Result<ServerProbe, String> {
    let mut agent_err: Option<String> = None;

    if server.transport != ServerTransport::Ssh {
        if agent::is_live(server) {
            return Ok(probe_via_agent(server));
        }

        let err = "Agent not connected".to_string();
        if server.transport == ServerTransport::Agent {
            return Err(err);
        }
        agent_err = Some(err);
    }

    let key = key.ok_or_else(|| match agent_err.as_deref() {
        Some(err) => format!("{err}; no SSH key for fallback"),
        None => "No SSH key attached to this server".to_string(),
    })?;

    let mut probe = probe_via_ssh(server, key).await?;
    probe.fallback_reason = agent_err;
    Ok(probe)
}

#[cfg(test)]
#[path = "ssh_test.rs"]
mod tests;
