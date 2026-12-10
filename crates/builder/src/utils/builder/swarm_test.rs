use super::*;

#[test]
fn swarm_overlay_network_is_accepted() {
    assert!(ensure_network_compatible("openoxide-network", "overlay", "swarm").is_ok());
    assert!(ensure_network_compatible("openoxide-network", "Overlay", "Swarm").is_ok());
}

#[test]
fn prepopulated_bridge_network_is_rejected() {
    let error = ensure_network_compatible("openoxide-network", "bridge", "local").unwrap_err();
    let message = error.to_string();
    assert!(message.contains("driver 'bridge'"), "{message}");
    assert!(message.contains("scope 'local'"), "{message}");
    assert!(message.contains("overlay network"), "{message}");
}
