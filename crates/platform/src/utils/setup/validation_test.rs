#[test]
fn detects_docker_published_ports() {
    let ps = "0.0.0.0:80->80/tcp, [::]:80->80/tcp, 0.0.0.0:443->443/udp";
    assert!(super::port_held_by_docker(ps, 80));
    assert!(super::port_held_by_docker(ps, 443));
    assert!(!super::port_held_by_docker(ps, 8080));
    assert!(!super::port_held_by_docker("0.0.0.0:8080->8080/tcp", 80));
}

use super::*;

#[test]
fn parses_quoted_and_unquoted_os_ids() {
    assert_eq!(normalized_os_id("NAME=Ubuntu\nID=ubuntu\n"), "ubuntu");
    assert_eq!(normalized_os_id("NAME=Alpine\nID=\"alpine\"\n"), "alpine");
    assert_eq!(normalized_os_id("ID=linuxmint\n"), "ubuntu");
    assert!(supported_os("ubuntu"));
    assert!(!supported_os("plan9"));
}

#[test]
fn detects_exact_listening_port_without_prefix_collisions() {
    let output = "tcp LISTEN 0 4096 0.0.0.0:8080 0.0.0.0:*\n\
                      tcp LISTEN 0 4096 [::]:443 [::]:*\n";
    assert!(port_is_listening(output, 8080));
    assert!(port_is_listening(output, 443));
    assert!(!port_is_listening(output, 80));
}
