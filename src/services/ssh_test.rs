use super::*;

#[test]
fn authorizing_a_key_appends_it_once_with_private_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let home = tempfile::tempdir().unwrap();
    let key = "ssh-ed25519 AAAA it's me";
    for _ in 0..2 {
        let status = std::process::Command::new("sh")
            .args(["-c", &shell_command(&authorize_key_script(key), false)])
            .env("HOME", home.path())
            .status()
            .unwrap();
        assert!(status.success());
    }

    let file = home.path().join(".ssh/authorized_keys");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{key}\n"));
    assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn probe_reports_the_pretty_os_name_wherever_os_release_lists_it() {
    let output = "NAME=Fedora\nPRETTY_NAME=\"Fedora Linux 45\"\nLOGO=fedora-logo-icon\nDocker version 29.0.0\n";
    assert_eq!(
        parse_probe(output),
        ("Fedora Linux 45".into(), Some("Docker version 29.0.0".into()))
    );
    assert_eq!(parse_probe("LOGO=x\nnone\n"), ("unknown".into(), None));
}

#[test]
fn a_failed_docker_group_change_only_warns() {
    let script = join_docker_group_script("ec2-user");
    assert!(script.contains("usermod '-aG' 'docker' 'ec2-user'"), "{script}");
    assert!(script.contains("Warning"), "{script}");
    let status = std::process::Command::new("sh")
        .args(["-c", &format!("set -e\nusermod() {{ return 6; }}\n{script}")])
        .status()
        .unwrap();
    assert!(status.success());
}
