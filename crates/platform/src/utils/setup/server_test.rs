use super::*;

#[test]
fn oneshot_script_distributes_mtls_when_material_present() {
    let config = SetupConfig {
        agent_server_id: Some(7),
        agent_panel_url: Some("http://panel:4000".into()),
        agent_token: Some("tok".into()),
        agent_mtls_ca_cert: Some("CA-PEM".into()),
        agent_mtls_cert: Some("AGENT-PEM".into()),
        agent_mtls_key: Some("KEY-PEM".into()),
        ..Default::default()
    };
    let script = ServerSetup::new_local(config).compile_oneshot_script(false);

    assert!(script.contains("/mtls"));
    assert!(script.contains("ca.crt"));
    assert!(script.contains("agent.key"));
    assert!(script.contains("AGENT_TLS_CERT"));
    assert!(script.contains("AGENT_TLS_CLIENT_CA"));
    assert!(script.contains("/etc/openoxide/mtls"));
}

#[test]
fn oneshot_script_skips_mtls_when_material_absent() {
    let config = SetupConfig {
        agent_server_id: Some(7),
        ..Default::default()
    };
    let script = ServerSetup::new_local(config).compile_oneshot_script(false);
    assert!(!script.contains("AGENT_TLS_CERT"));
}

#[test]
fn agent_create_grants_host_shell_prerequisites() {
    // The direct host shell setns'es into /host/proc/1/ns/* — it needs the
    // host-root bind mount and --pid=host because the kernel refuses to join
    // an ancestor PID namespace. Caps alone are not enough: the default
    // seccomp profile blocks setns(), so the agent runs --privileged.
    let setup = ServerSetup::new_local(SetupConfig::default());
    let script = setup.compile_oneshot_script(false);
    // Every argv token is shell-quoted by the builder, so match the
    // rendered flag rather than a raw `--privileged`.
    assert!(script.contains("'--privileged'"), "{script}");
    assert!(script.contains("'--pid' 'host'"), "{script}");
    assert!(script.contains("/:/host:ro"), "{script}");
}

fn host_mount(rw: bool) -> crate::utils::docker::core::types::ContainerInspectMount {
    crate::utils::docker::core::types::ContainerInspectMount {
        destination: "/host".into(),
        source: "/".into(),
        rw,
        ..Default::default()
    }
}

/// A real agent container: Docker reports the privileged flag and added
/// capabilities with their `CAP_` prefix.
fn host_shell_host_config() -> serde_json::Value {
    serde_json::json!({
        "PidMode": "host",
        "Privileged": true,
        "CapAdd": ["CAP_SYS_ADMIN", "CAP_SYS_PTRACE", "CAP_NET_ADMIN"],
        "Binds": ["/lib/modules:/lib/modules:ro"],
        "PortBindings": {"51820/udp": [{}]}
    })
}

#[test]
fn running_privileged_agent_with_host_bind_is_left_alone() {
    assert!(agent_supports_direct_host_shell(
        &[host_mount(false)],
        &host_shell_host_config()
    ));

    // `-v /:/host:ro` shows up as a HostConfig bind instead of a Mount entry.
    let binds = serde_json::json!({
        "PidMode": "host",
        "Privileged": true,
        "CapAdd": ["CAP_SYS_ADMIN", "CAP_SYS_PTRACE"],
        "Binds": ["/var/run/docker.sock:/var/run/docker.sock", "/:/host:ro", "/lib/modules:/lib/modules:ro"],
        "PortBindings": {"51820/udp": [{}]}
    });
    assert!(agent_supports_direct_host_shell(&[], &binds));
}

#[test]
fn stale_agent_container_is_recreated_for_the_host_shell() {
    // The first guess was caps alone; setns() is seccomp-gated, so an agent
    // without --privileged still cannot open the namespace symlinks.
    let cap_only = serde_json::json!({
        "PidMode": "host",
        "CapAdd": ["CAP_SYS_ADMIN", "CAP_SYS_PTRACE"],
    });
    assert!(!agent_supports_direct_host_shell(&[host_mount(false)], &cap_only));

    let no_caps = serde_json::json!({ "PidMode": "host", "CapAdd": ["NET_ADMIN"] });
    assert!(!agent_supports_direct_host_shell(&[host_mount(false)], &no_caps));

    // A writable host bind, and no host bind at all, both fail too.
    let full = host_shell_host_config();
    assert!(!agent_supports_direct_host_shell(&[host_mount(true)], &full));
    assert!(!agent_supports_direct_host_shell(&[], &full));

    // Nested PID namespace: the PID setns returns EINVAL, which the panel
    // would otherwise never look at again.
    let nested_pid = serde_json::json!({
        "PidMode": "",
        "Privileged": true,
        "CapAdd": ["CAP_SYS_ADMIN", "CAP_SYS_PTRACE"],
    });
    assert!(!agent_supports_direct_host_shell(&[host_mount(false)], &nested_pid));
}

#[test]
fn oneshot_setup_script_contains_expected_steps() {
    let setup = ServerSetup::new_local(SetupConfig::default());
    let script = setup.compile_oneshot_script(true);

    assert!(script.starts_with("set -e\n"));

    assert!(!script.contains("apt-get 'install' '-y' 'jq'"));
    assert!(!script.contains("apt-get 'install' '-y' 'bash'"));
    assert!(script.contains("echo '[INFO] Checking Docker installation'"));
    assert!(script.contains("echo '[INFO] Checking Traefik container'"));
    assert!(script.contains("Removing directory created at Traefik config file path"));
    assert!(script.contains("https://get.docker.com"));
    assert!(!script.contains("https://nixpacks.com/install.sh"));
    assert!(!script.contains("_openoxide_pack_url="));
    assert!(script.contains(
            "_openoxide_vpn_addr=$(ip '-4' '-o' 'addr' 'show' | grep '-E' '^[0-9]+: (tailscale|wg|zt|wt|nebula|ipsec|ppp|tun|tap)' | grep '-oE' '([0-9]+\\.){3}[0-9]+' | head '-n' '1')"
        ));
    assert!(script.contains("test '-n' \"$_openoxide_vpn_addr\""));
    assert!(script.contains("docker swarm init --advertise-addr $_openoxide_vpn_addr"));
    assert!(script.contains("test '-n' \"$_openoxide_cgnat_addr\""));
    assert!(script.contains("docker swarm init --advertise-addr $_openoxide_cgnat_addr"));
    assert!(script.contains("^100\\.(6[4-9]|[7-9][0-9]|1[01][0-9]|12[0-7])\\."));
    assert!(script.contains("hostname '-I' | awk"));
    assert!(script.contains("[ -z \"$_openoxide_advertise_addr\" ] && _openoxide_advertise_addr="));
    assert!(!script.contains("https://ifconfig.io"));
    assert!(script.contains("docker swarm init --advertise-addr $_openoxide_advertise_addr"));
    assert!(script.contains("docker network create --driver overlay --attachable openoxide"));
    assert!(script.contains("traefik:v"));
    assert!(script.contains("dubeyanand/openoxide-agent:latest"));
    assert!(script.contains("uname '-m'"));
    assert!(script.contains("Skipping OpenOxide agent on ARM64; image has no arm64 manifest"));
    assert!(script.contains("Checking OpenOxide agent container"));
    assert!(script.contains("'--name' 'openoxide-agent'"));
}

#[test]
fn agent_image_is_skipped_on_arm64() {
    assert!(agent_image_unsupported("aarch64"));
    assert!(agent_image_unsupported("arm64"));
    assert!(!agent_image_unsupported("x86_64"));
}

#[test]
fn oneshot_setup_script_can_skip_dependency_steps() {
    let setup = ServerSetup::new_local(SetupConfig::default());
    let script = setup.compile_oneshot_script(false);

    assert!(!script.contains("https://get.docker.com"));
    assert!(!script.contains("https://nixpacks.com/install.sh"));
    assert!(script.contains("docker swarm init"));
    assert!(script.contains("docker network create --driver overlay --attachable openoxide"));
}

#[test]
fn oneshot_setup_script_has_valid_shell_syntax() {
    use std::io::Write;
    use std::process::{Command as ProcessCommand, Stdio};

    let setup = ServerSetup::new_local(SetupConfig::default());
    let script = setup.compile_oneshot_script(true);
    let mut child = ProcessCommand::new("sh")
        .arg("-n")
        .stdin(Stdio::piped())
        .spawn()
        .expect("spawn sh -n");

    child
        .stdin
        .as_mut()
        .expect("open sh stdin")
        .write_all(script.as_bytes())
        .expect("write generated script");

    let status = child.wait().expect("wait for sh -n");
    assert!(status.success(), "generated script failed sh -n");
}

#[test]
fn generated_deploy_setup_uses_flat_elif_chains() {
    let setup = ServerSetup::new_local(SetupConfig::default());
    let script = setup.compile_oneshot_script(true);

    println!("\n===== GENERATED DEPLOY SERVER SETUP =====\n{script}");

    assert!(script.contains("elif test \"$_openoxide_arch\" '=' 'arm64'; then"));
    assert!(!script.contains("else\n  if test \"$_openoxide_arch\" '=' 'arm64'; then"));
}

#[test]
fn generated_build_server_setup_stops_before_deploy_only_steps() {
    let config = SetupConfig {
        build_server: true,
        ..Default::default()
    };
    let setup = ServerSetup::new_local(config);
    let script = setup.compile_oneshot_script(true);

    println!("\n===== GENERATED BUILD SERVER SETUP =====\n{script}");

    assert!(script.contains("https://get.docker.com"));

    assert!(!script.contains("https://nixpacks.com/install.sh"));
    assert!(!script.contains("_openoxide_pack_url="));
    assert!(!script.contains("docker swarm init"));
    assert!(!script.contains("docker network create --driver overlay"));
    assert!(!script.contains("traefik:v"));
    assert!(!script.contains("dubeyanand/openoxide-agent:latest"));
}

#[test]
fn toolbox_hosts_do_not_get_rclone_installed_on_the_os() {
    let host = ServerSetup::new_local(SetupConfig::default()).compile_oneshot_script(true);
    assert!(host.contains("rclone"));

    let toolbox = ServerSetup::new_local(SetupConfig {
        toolbox: true,
        ..Default::default()
    })
    .compile_oneshot_script(true);
    assert!(!toolbox.contains("rclone"));
}

#[test]
fn traefik_publishes_only_web_ports() {
    let script = ServerSetup::new_local(SetupConfig::default()).compile_oneshot_script(true);

    assert!(script.contains("443:443"), "{script}");
    assert!(!script.contains("8080"), "{script}");
}
