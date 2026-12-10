use super::*;

#[test]
fn install_scripts_upload_a_verified_binary_outside_the_host_writable_roots() {
    let env_script = prepare_env_script();
    let upload_script = upload_binary_script("abc123");

    assert!(env_script.contains("/etc/openoxide/agent.env"));
    assert!(env_script.contains("chmod '0600'"));

    assert!(upload_script.contains("tee '/usr/local/bin/openoxide-host.new'"));
    assert!(upload_script.contains("sha256sum '-c' '-'"));
    assert!(upload_script.contains("chmod '0755'"));
    assert!(upload_script.contains("mv '/usr/local/bin/openoxide-host.new' '/usr/local/bin/openoxide-host'"));
    assert!(!upload_script.contains("curl"));
}

/// Runs the real upload and rollback scripts against a temporary root with a stub `systemctl`.
#[test]
fn upgrades_keep_the_running_host_and_rollback_restores_it() {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    let root = tempfile::tempdir().unwrap();
    let path = |name: &str| root.path().join(name.trim_start_matches('/'));
    for dir in ["/usr/local/bin", "/etc/systemd/system", "/stubs"] {
        std::fs::create_dir_all(path(dir)).unwrap();
    }
    for stub in ["systemctl", "sleep"] {
        let file = path("/stubs").join(stub);
        std::fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let run = |script: String, stdin: &[u8]| {
        let prefix = root.path().display();
        let script = script
            .replace("/usr/local/bin", &format!("{prefix}/usr/local/bin"))
            .replace("/etc/systemd", &format!("{prefix}/etc/systemd"));
        let search = format!("{}:{}", path("/stubs").display(), std::env::var("PATH").unwrap());
        let mut child = std::process::Command::new("sh")
            .args(["-c", &format!("set -e\n{script}")])
            .env("PATH", search)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // A script that fails before reading stdin closes the pipe.
        let _ = child.stdin.take().unwrap().write_all(stdin);
        let output = child.wait_with_output().unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    };
    let upload = |bytes: &[u8]| run(upload_binary_script(&releases::hex_digest(bytes)), bytes);

    assert!(!run(rollback_script(), b"").0, "nothing to roll back to yet");

    let (ok, output) = upload(b"v1");
    assert!(ok && !output.contains(REPLACED_MARKER));
    assert!(!path(PREVIOUS_BINARY_PATH).exists());
    std::fs::write(path(UNIT_PATH), "unit v1").unwrap();

    let (ok, output) = upload(b"v2");
    assert!(ok && output.contains(REPLACED_MARKER));
    assert_eq!(std::fs::read(path(PREVIOUS_BINARY_PATH)).unwrap(), b"v1");

    // Reinstalling the same build must not overwrite the rollback target.
    let (ok, output) = upload(b"v2");
    assert!(ok && !output.contains(REPLACED_MARKER));
    assert_eq!(std::fs::read(path(PREVIOUS_BINARY_PATH)).unwrap(), b"v1");

    std::fs::write(path(UNIT_PATH), "unit v2").unwrap();
    assert!(run(rollback_script(), b"").0);
    assert_eq!(std::fs::read(path(BINARY_PATH)).unwrap(), b"v1");
    assert_eq!(std::fs::read_to_string(path(UNIT_PATH)).unwrap(), "unit v1");
    assert!(path(PREVIOUS_BINARY_PATH).exists());
}

#[test]
fn unit_runs_the_installed_binary_with_the_env_file() {
    assert!(UNIT.contains(&format!("ExecStart={BINARY_PATH}\n")));
    assert!(UNIT.contains(&format!("EnvironmentFile={ENV_PATH}\n")));
    assert!(UNIT.contains("Restart=always\n"));
    assert!(UNIT.contains("WantedBy=multi-user.target"));
    assert!(write_unit_script().contains("daemon-reload"));
}

#[test]
fn preflight_requires_systemd_and_git_without_touching_the_host() {
    let script = preflight_script();
    assert!(script.contains("/run/systemd/system"));
    assert!(script.contains("command -v git"));
    assert!(!script.contains("docker") && !script.contains("mkdir"));
}

#[test]
fn cutover_copies_data_then_removes_the_container_then_starts_the_service() {
    let script = cutover_script();
    let position = |needle: &str| script.find(needle).unwrap_or_else(|| panic!("missing {needle}"));

    let copy = position("--skip-old-files");
    let remove_container = position("docker container rm --force openoxide-agent");
    let start = position("systemctl restart 'openoxide-host'");
    let verify = position("is-active");
    let cleanup = position("/var/lib/openoxide/bin/openoxide-host");

    assert!(copy < remove_container);
    assert!(remove_container < start);
    assert!(start < verify);
    assert!(verify < cleanup);
}

#[test]
fn uninstall_removes_the_service_and_keeps_app_data() {
    let script = uninstall_script();
    assert!(script.contains("disable --now 'openoxide-host'"));
    assert!(script.contains("/etc/systemd/system/openoxide-host.service"));
    assert!(script.contains("/usr/local/bin/openoxide-host"));
    assert!(!script.contains("/opt/openoxide"));
}

#[test]
fn generated_scripts_are_valid_shell() {
    for script in [
        preflight_script(),
        prepare_env_script(),
        upload_binary_script("abc123"),
        write_unit_script(),
        cutover_script(),
        rollback_script(),
        state_script(),
        uninstall_script(),
    ] {
        let status = std::process::Command::new("sh")
            .args(["-n", "-c", &script])
            .status()
            .unwrap();
        assert!(status.success(), "{script}");
    }
}

#[test]
fn host_env_enables_shell_and_tunnel_when_configured() {
    let env = host_env_file("7.secret", Some("10.0.0.1:7443"), true, false);
    assert!(env.contains("OPENOXIDE_TOKEN=7.secret\n"));
    assert!(env.contains("OPENOXIDE_TUNNEL_URL=10.0.0.1:7443\n"));
    assert!(env.contains("OPENOXIDE_ALLOW_SHELL=1\n"));

    let bare = host_env_file("7.secret", None, false, false);
    assert!(!bare.contains("TUNNEL") && !bare.contains("ALLOW_SHELL"));
}

#[test]
fn detects_loopback_hosts() {
    assert!(is_loopback_host("localhost"));
    assert!(is_loopback_host("127.0.0.1"));
    assert!(!is_loopback_host("192.168.122.82"));
}
