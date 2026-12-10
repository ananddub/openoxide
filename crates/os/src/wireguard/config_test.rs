use super::{
    WireGuardConfig, WireGuardConfigBuilder, WireGuardConfigError, WireGuardHook, WireGuardPeer, WireGuardPeerBuilder,
    WireGuardRoutingTable,
};

const PRIVATE_KEY: &str = "DM5qhLAE20PG9BbfBCger+Ac9D2NDOwCtY1rbYDLf34=";
const PUBLIC_KEY: &str = "nwQHKWewX3F+JSitCr3JSYVfwJg1Gc9kU12xjz5HpmM=";
const SECOND_PUBLIC_KEY: &str = "K7gNU3sdo+OL0wNhqoVWhr3g6s1xYv72ol/pe/Unols=";

#[test]
fn renders_wireguard_configuration() {
    let rendered = WireGuardConfig {
        private_key: PRIVATE_KEY.into(),
        addresses: vec!["10.77.1.1/24".into()],
        listen_port: Some(51820),
        peers: vec![WireGuardPeer {
            public_key: PUBLIC_KEY.into(),
            allowed_ips: vec!["10.77.1.2/32".into()],
            endpoint: Some("panel.example.com:51820".into()),
            persistent_keepalive: Some(25),
        }],
        ..Default::default()
    }
    .render();
    assert!(rendered.contains("ListenPort = 51820"));
    assert!(rendered.contains("AllowedIPs = 10.77.1.2/32"));
    assert!(rendered.contains("PersistentKeepalive = 25"));
}

#[test]
fn builder_renders_all_wg_quick_interface_options() {
    let config = WireGuardConfigBuilder::new(PRIVATE_KEY)
        .address("10.77.1.1/24")
        .listen_port(51820)
        .dns("1.1.1.1".parse().unwrap())
        .mtu(1380)
        .table(WireGuardRoutingTable::Off)
        .pre_up(WireGuardHook::new("ip").unwrap().arg("link").unwrap())
        .post_up(WireGuardHook::new("true").unwrap())
        .pre_down(WireGuardHook::new("true").unwrap())
        .post_down(WireGuardHook::new("true").unwrap())
        .save_config(true)
        .peer(
            WireGuardPeerBuilder::new(PUBLIC_KEY)
                .allowed_ip("10.77.1.2/32")
                .build()
                .unwrap(),
        )
        .build()
        .unwrap()
        .render();
    assert!(config.contains("DNS = 1.1.1.1"));
    assert!(config.contains("MTU = 1380"));
    assert!(config.contains("Table = off"));
    assert!(config.contains("PreUp = 'ip' 'link'"));
    assert!(config.contains("PostDown = 'true'"));
    assert!(config.contains("SaveConfig = true"));
}

fn valid_config() -> WireGuardConfig {
    WireGuardConfig {
        private_key: PRIVATE_KEY.into(),
        addresses: vec!["10.77.1.1/24".into()],
        listen_port: Some(51820),
        peers: vec![WireGuardPeer {
            public_key: PUBLIC_KEY.into(),
            allowed_ips: vec!["10.77.1.2/32".into()],
            endpoint: Some("panel.example.com:51820".into()),
            persistent_keepalive: Some(20),
        }],
        ..Default::default()
    }
}

#[test]
fn validates_typed_keys_routes_and_endpoint() {
    assert_eq!(valid_config().validate(), Ok(()));

    let mut injected = valid_config();
    injected.peers[0].endpoint = Some("panel.example.com:51820\nPostUp = evil".into());
    assert_eq!(injected.validate(), Err(WireGuardConfigError::InvalidEndpoint));

    let mut bad_key = valid_config();
    bad_key.peers[0].public_key = "not-a-wireguard-key".into();
    assert_eq!(bad_key.validate(), Err(WireGuardConfigError::InvalidPublicKey));
}

#[test]
fn rejects_default_and_duplicate_routes() {
    let mut full_tunnel = valid_config();
    full_tunnel.peers[0].allowed_ips = vec!["0.0.0.0/0".into()];
    assert_eq!(
        full_tunnel.validate(),
        Err(WireGuardConfigError::DefaultRouteNotAllowed)
    );

    let mut duplicate = valid_config();
    let mut second = duplicate.peers[0].clone();
    second.public_key = SECOND_PUBLIC_KEY.into();
    duplicate.peers.push(second);
    assert_eq!(
        duplicate.validate(),
        Err(WireGuardConfigError::DuplicateAllowedIp("10.77.1.2/32".into()))
    );
}

#[test]
fn rejects_ambiguous_interface_and_peer_state() {
    let mut no_address = valid_config();
    no_address.addresses.clear();
    assert_eq!(no_address.validate(), Err(WireGuardConfigError::MissingAddress));

    let mut duplicate_address = valid_config();
    duplicate_address.addresses.push("10.77.1.1/24".into());
    assert!(matches!(
        duplicate_address.validate(),
        Err(WireGuardConfigError::DuplicateAddress(_))
    ));

    let mut duplicate_peer = valid_config();
    let mut second = duplicate_peer.peers[0].clone();
    second.allowed_ips = vec!["10.77.1.3/32".into()];
    duplicate_peer.peers.push(second);
    assert_eq!(
        duplicate_peer.validate(),
        Err(WireGuardConfigError::DuplicatePeerPublicKey)
    );

    let mut missing_routes = valid_config();
    missing_routes.peers[0].allowed_ips.clear();
    assert_eq!(missing_routes.validate(), Err(WireGuardConfigError::MissingAllowedIps));

    let mut zero_port = valid_config();
    zero_port.listen_port = Some(0);
    assert_eq!(zero_port.validate(), Err(WireGuardConfigError::InvalidListenPort));

    let mut zero_endpoint_port = valid_config();
    zero_endpoint_port.peers[0].endpoint = Some("panel.example.com:0".into());
    assert_eq!(
        zero_endpoint_port.validate(),
        Err(WireGuardConfigError::InvalidEndpoint)
    );
}
