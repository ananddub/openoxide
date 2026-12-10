use super::*;
use crate::exec::{CommandExecutor, LocalExecutor, RemoteExecutor};
use crate::rclone::{RcloneBuilder, RcloneCommand, RcloneTarget};

fn create_dummy_key_file() -> tempfile::NamedTempFile {
    if let Ok(td) = std::env::var("TMPDIR")
        && !std::path::Path::new(&td).exists()
    {
        unsafe {
            std::env::set_var("TMPDIR", "/tmp");
        }
    }
    let mut f = tempfile::Builder::new()
        .prefix("openoxide-test-key-")
        .tempfile()
        .unwrap();
    f.write_all(b"dummy ssh key data").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = std::fs::metadata(f.path()).unwrap().permissions();
        permissions.set_mode(0o600);
        std::fs::set_permissions(f.path(), permissions).unwrap();
    }
    f
}

#[tokio::test]
async fn test_ssh() {
    // Integration smoke test: it transfers a file with the local `rclone`
    // binary into an SSH server that only some development machines run, so
    // report a skip instead of a failure when either half is missing.
    if std::process::Command::new("rclone").arg("--version").output().is_err() {
        eprintln!("skipping rclone/ssh integration test: rclone is not installed");
        return;
    }
    use std::net::ToSocketAddrs;
    let ssh_addr = ("lima", 22_u16)
        .to_socket_addrs()
        .ok()
        .and_then(|mut addresses| addresses.next());
    let reachable = ssh_addr.is_some_and(|address| {
        std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(2)).is_ok()
    });
    if !reachable {
        eprintln!("skipping rclone/ssh integration test: no SSH server reachable at lima:22");
        return;
    }

    let ssh = RemoteExecutor::new(
        "lima".to_string(),
        22,
        "das".to_string(),
        SshAuth::Password("1".to_string()),
        SshHostKey::InsecureAcceptAny,
    );

    // 1. Create a dummy local file to transfer
    let test_file_path = "/tmp/openoxide-test-rclone.txt";
    std::fs::write(test_file_path, "Hello from openoxide via rclone!").unwrap();

    // 2. Define source (local file) and destination (remote SFTP server via SSH auth)
    let src = RcloneTarget::Local {
        path: test_file_path.to_string(),
    };
    let dest = RcloneTarget::Sftp {
        host: "lima".to_string(),
        port: Some(22),
        user: "das".to_string(),
        pass: Some("1".to_string()), // SFTP password
        key_file: None,
        key_use_agent: false,
        path: "/tmp/rclone-uploaded.txt".to_string(),
    };

    // 3. Build Rclone command to copy the file
    let rclone = RcloneBuilder::new(RcloneCommand::Copyto).source(src).destination(dest);

    // 4. Run Rclone locally to transfer the file
    let local_executor = CommandExecutor::Local(LocalExecutor::new());
    match rclone.execute(&local_executor).await {
        Ok(out) => {
            assert!(out.status.success(), "Rclone command failed: {:?}", out.stderr);
            println!(
                "Rclone upload success: stdout={:?}, stderr={:?}",
                out.stdout, out.stderr
            );
        }
        Err(e) => {
            panic!("Rclone upload execution attempt finished with: {e:?}");
        }
    }

    // 5. Verify the file exists and has correct content on the remote server
    match ssh.run("cat", &["/tmp/rclone-uploaded.txt"]).await {
        Ok(v) => {
            assert_eq!(v.stdout.trim(), "Hello from openoxide via rclone!");
            println!(
                "Remote file verification: stdout={:?}, err={:?}, status={:?}",
                v.stdout, v.stderr, v.status
            );
        }
        Err(e) => {
            panic!("Remote verification failed: {e:?}");
        }
    }

    // Clean up remote file
    let _ = ssh.run("rm", &["-f", "/tmp/rclone-uploaded.txt"]).await;

    // Clean up local file
    let _ = std::fs::remove_file(test_file_path);
}

#[tokio::test]
async fn test_ssh_builder_defaults() {
    let key_file = create_dummy_key_file();
    let builder = SshBuilder::new(
        "1.2.3.4".to_string(),
        "deploy".to_string(),
        SshAuth::KeyFile(key_file.path().to_path_buf()),
        SshHostKey::InsecureAcceptAny,
    );

    let (args, temp_key, temp_askpass, agent_socket) = builder.build_args().await.unwrap();
    assert!(temp_key.is_none());
    assert!(temp_askpass.is_none());
    assert!(agent_socket.is_none());

    // BatchMode=yes must be present
    assert!(args.iter().any(|i: &String| i == "BatchMode=yes"));

    // InsecureAcceptAny must use UserKnownHostsFile=/dev/null and StrictHostKeyChecking=no
    assert!(args.iter().any(|i: &String| i == "UserKnownHostsFile=/dev/null"));
    assert!(args.iter().any(|i: &String| i == "StrictHostKeyChecking=no"));

    // Multiplexing must be auto enabled by default
    assert!(args.iter().any(|i: &String| i == "ControlMaster=auto"));
    assert!(args.iter().any(|arg| arg.starts_with("ControlPath=")));
    assert!(args.iter().any(|i: &String| i == "ControlPersist=10m"));
}

#[tokio::test]
async fn test_pinned_sha256_known_hosts_command() {
    let key_file = create_dummy_key_file();
    let fingerprint = "SHA256:uNiVv6W1nE1G5fHqJqF5fK4zL7/zN5lK3y/8K6=";
    let builder = SshBuilder::new(
        "1.2.3.4".to_string(),
        "deploy".to_string(),
        SshAuth::KeyFile(key_file.path().to_path_buf()),
        SshHostKey::PinnedSha256(fingerprint.to_string()),
    );

    let (args, _, _, _) = builder.build_args().await.unwrap();

    // StrictHostKeyChecking=yes must be set to prevent fallback
    assert!(args.iter().any(|i: &String| i == "StrictHostKeyChecking=yes"));

    // KnownHostsCommand must be configured
    assert!(args.iter().any(|arg| arg.starts_with("KnownHostsCommand=")));
    let kh_cmd = args.iter().find(|arg| arg.starts_with("KnownHostsCommand=")).unwrap();
    assert!(kh_cmd.contains("SHA256:uNiVv6W1nE1G5fHqJqF5fK4zL7/zN5lK3y/8K6="));
}

#[tokio::test]
async fn test_agent_with_socket_isolation() {
    let socket_path = PathBuf::from("/run/user/1000/ssh-agent.sock");
    let builder = SshBuilder::new(
        "1.2.3.4".to_string(),
        "deploy".to_string(),
        SshAuth::AgentWithSocket(socket_path.clone()),
        SshHostKey::InsecureAcceptAny,
    );

    let (args, _, _, agent_socket) = builder.build_args().await.unwrap();
    assert_eq!(agent_socket, Some(socket_path));

    // IdentitiesOnly=no must be set so that agent is queried
    assert!(args.iter().any(|i: &String| i == "IdentitiesOnly=no"));
}

#[tokio::test]
async fn test_quiet_and_verbose_mutual_exclusivity() {
    let key_file = create_dummy_key_file();
    let builder = SshBuilder::new(
        "1.2.3.4".to_string(),
        "deploy".to_string(),
        SshAuth::KeyFile(key_file.path().to_path_buf()),
        SshHostKey::InsecureAcceptAny,
    )
    .quiet(true)
    .verbose(2);

    let res = builder.build_args().await;
    assert!(res.is_err());
    assert_eq!(
        res.unwrap_err().to_string(),
        "Quiet (-q) and Verbose (-v) options are mutually exclusive."
    );
}

#[tokio::test]
async fn test_ip_version_flags() {
    let key_file = create_dummy_key_file();
    let builder = SshBuilder::new(
        "1.2.3.4".to_string(),
        "deploy".to_string(),
        SshAuth::KeyFile(key_file.path().to_path_buf()),
        SshHostKey::InsecureAcceptAny,
    )
    .ipv4_only();

    let (args, _, _, _) = builder.build_args().await.unwrap();
    assert!(args.iter().any(|i: &String| i == "-4"));
    assert!(!args.iter().any(|i: &String| i == "-6"));
}

#[tokio::test]
async fn test_password_auth_askpass_generation() {
    let builder = SshBuilder::new(
        "1.2.3.4".to_string(),
        "deploy".to_string(),
        SshAuth::Password("SuperSecret123".to_string()),
        SshHostKey::InsecureAcceptAny,
    );

    let (args, temp_key, temp_askpass, agent_socket) = builder.build_args().await.unwrap();
    assert!(temp_key.is_none());
    assert!(temp_askpass.is_some());
    assert!(agent_socket.is_none());

    // BatchMode=no must be present for password askpass support
    assert!(args.iter().any(|i: &String| i == "BatchMode=no"));

    let askpass_file = temp_askpass.unwrap();
    let content = std::fs::read_to_string(&askpass_file).unwrap();
    assert!(content.contains("SuperSecret123"));

    let metadata = std::fs::metadata(&askpass_file).unwrap();
    assert_eq!(metadata.permissions().mode() & 0o777, 0o700);
}

/// The point of routing `KeyPair` through an agent: the private key must
/// never be written anywhere a process or a disk image could recover it.
/// A real ssh-agent is started here, so this also proves `ssh-add` accepts
/// what we feed it.
#[tokio::test]
async fn a_private_key_goes_into_an_agent_not_a_file() {
    let key = crate::ssh::generate_keypair("ed25519").unwrap().0;

    let builder = SshBuilder::new(
        "1.2.3.4".to_string(),
        "deploy".to_string(),
        SshAuth::KeyPair {
            private_key: key,
            public_key: None,
            passphrase: None,
        },
        SshHostKey::InsecureAcceptAny,
    );

    let (args, agent, _, agent_socket) = builder.build_args().await.unwrap();
    let agent = agent.expect("a keypair must start an agent");

    // No identity file: nothing was written for ssh to read.
    assert!(
        !args.iter().any(|i: &String| i == "-i"),
        "the key must not be passed as a file"
    );
    // ssh has to be told to consult the agent.
    assert!(args.iter().any(|i: &String| i == "IdentitiesOnly=no"));
    assert!(args.iter().any(|i: &String| i == "IdentityFile=none"));
    assert!(args.iter().any(|i: &String| i == "PreferredAuthentications=publickey"));
    assert_eq!(
        agent_socket.as_deref(),
        Some(agent.socket_path.as_path()),
        "the agent's socket must be handed to ssh"
    );
    assert!(
        agent.socket_path.exists(),
        "the agent socket should be live while the session is held"
    );
}

/// A key file readable by anyone but its owner is rejected by ssh itself,
/// so the permissions must be right at creation — not set afterwards, which
/// would leave a window where the key is world-readable.
#[test]
fn secrets_are_created_with_restrictive_permissions() {
    let key = write_secret("openoxide-test-key-", b"secret", 0o600).unwrap();
    assert_eq!(std::fs::metadata(&key).unwrap().permissions().mode() & 0o777, 0o600);

    let script = write_secret("openoxide-test-askpass-", b"#!/bin/sh\n", 0o700).unwrap();
    assert_eq!(std::fs::metadata(&script).unwrap().permissions().mode() & 0o777, 0o700);
}

/// TempPath deletes on drop, so a finished connection leaves nothing behind.
#[test]
fn a_secret_is_removed_when_dropped() {
    let path = {
        let secret = write_secret("openoxide-test-drop-", b"x", 0o600).unwrap();
        secret.to_path_buf()
    };

    assert!(!path.exists(), "the secret should be gone after drop");
}
