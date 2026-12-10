use super::{parse_allowed_ips, parse_handshakes, parse_peer_public_keys, route_destinations};
use crate::wireguard::{WireGuardConfig, WireGuardPeer};

const KEY_ONE: &str = "DM5qhLAE20PG9BbfBCger+Ac9D2NDOwCtY1rbYDLf34=";
const KEY_TWO: &str = "nwQHKWewX3F+JSitCr3JSYVfwJg1Gc9kU12xjz5HpmM=";

#[test]
fn installs_routes_for_every_peer_allowed_ip() {
    let config = WireGuardConfig {
        private_key: KEY_ONE.into(),
        addresses: vec!["10.77.8.1/24".into()],
        peers: vec![WireGuardPeer {
            public_key: KEY_TWO.into(),
            allowed_ips: vec!["10.77.8.2/32".into(), "192.168.1.0/24".into()],
            endpoint: None,
            persistent_keepalive: None,
        }],
        ..Default::default()
    };
    assert_eq!(route_destinations(&config), ["10.77.8.2/32", "192.168.1.0/24"]);
}

#[test]
fn parses_latest_handshakes() {
    let values = parse_handshakes(&format!("{KEY_ONE}\t0\n{KEY_TWO}\t1720000000\n")).unwrap();
    assert_eq!(values[0].timestamp, None);
    assert_eq!(values[1].timestamp, Some(1_720_000_000));
}

#[test]
fn strictly_parses_allowed_ips_and_peer_keys() {
    let routes = parse_allowed_ips(&format!(
        "{KEY_ONE}\t10.90.0.2/32 172.19.0.9/16\n{KEY_TWO}\tfd00::2/128\n"
    ))
    .unwrap();
    assert_eq!(routes, ["10.90.0.2/32", "172.19.0.0/16", "fd00::2/128"]);

    let peers = parse_peer_public_keys(&format!("{KEY_ONE}\n{KEY_TWO}\n")).unwrap();
    assert_eq!(peers, [KEY_ONE, KEY_TWO]);
}

#[test]
fn rejects_malformed_or_duplicate_runtime_state() {
    assert!(parse_allowed_ips("missing-tab").is_err());
    assert!(parse_allowed_ips(&format!("{KEY_ONE}\tnot-a-cidr\n")).is_err());
    assert!(parse_allowed_ips(&format!("{KEY_ONE}\t10.90.0.2/32\n{KEY_TWO}\t10.90.0.2/32\n")).is_err());
    assert!(parse_peer_public_keys(&format!("{KEY_ONE}\n{KEY_ONE}\n")).is_err());
    assert!(parse_handshakes(&format!("{KEY_ONE}\t-1\n")).is_err());
}
