use app::services::deploy::is_stale_network_error;

#[test]
fn detects_a_container_attached_to_a_deleted_network() {
    let daemon = "Container 4-postgres-1 Error response from daemon: failed to set up container networking: \
        Could not attach to network f1df: rpc error: code = NotFound desc = network f1df not found";
    assert!(is_stale_network_error(daemon));
}

#[test]
fn ignores_other_compose_failures() {
    assert!(!is_stale_network_error("pull access denied for missing/image"));
    assert!(!is_stale_network_error(
        "Could not attach to network: permission denied"
    ));
}
