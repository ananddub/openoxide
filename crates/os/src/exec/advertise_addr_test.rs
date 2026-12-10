use super::*;

#[test]
fn prefers_tailscale_interface() {
    let output = "1: lo    inet 127.0.0.1/8 scope host lo\n\
             2: eth0    inet 192.168.1.20/24 scope global eth0\n\
             3: tailscale0    inet 100.102.184.2/32 scope global tailscale0";
    assert_eq!(first_vpn_addr(output), Some("100.102.184.2".to_string()));
}

#[test]
fn matches_netbird_interface_by_name() {
    let output = "1: lo    inet 127.0.0.1/8 scope host lo\n\
             2: eth0    inet 192.168.1.20/24 scope global eth0\n\
             3: wt0    inet 100.75.1.5/32 scope global wt0";
    assert_eq!(first_vpn_addr(output), Some("100.75.1.5".to_string()));
}

#[test]
fn falls_back_to_cgnat_range_when_iface_name_unknown() {
    let output = "1: lo    inet 127.0.0.1/8 scope host lo\n\
             2: eth0    inet 192.168.1.20/24 scope global eth0\n\
             3: custom-mesh0    inet 100.90.4.1/32 scope global custom-mesh0";
    assert_eq!(first_vpn_addr(output), Some("100.90.4.1".to_string()));
}

#[test]
fn no_vpn_interface_returns_none() {
    let output = "1: lo    inet 127.0.0.1/8 scope host lo\n\
             2: eth0    inet 192.168.1.20/24 scope global eth0";
    assert_eq!(first_vpn_addr(output), None);
}

#[test]
fn cgnat_range_boundaries() {
    assert!(is_cgnat_addr("100.64.0.1"));
    assert!(is_cgnat_addr("100.127.255.254"));
    assert!(!is_cgnat_addr("100.63.255.255"));
    assert!(!is_cgnat_addr("100.128.0.0"));
    assert!(!is_cgnat_addr("192.168.1.20"));
}

#[test]
fn hostname_fallback_skips_loopback() {
    let output = "127.0.0.1 192.168.1.20 10.0.0.5";
    assert_eq!(first_non_loopback(output), Some("192.168.1.20".to_string()));
}
