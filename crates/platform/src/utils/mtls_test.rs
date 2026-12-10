use super::*;

#[test]
fn generates_a_ca_signed_bundle() {
    let bundle = generate(&["openoxide-agent".into(), "127.0.0.1".into()]).unwrap();
    assert!(bundle.ca_cert.contains("BEGIN CERTIFICATE"));
    assert!(bundle.agent_server.cert.contains("BEGIN CERTIFICATE"));
    assert!(bundle.agent_server.key.contains("BEGIN PRIVATE KEY"));
    assert!(bundle.panel_client.cert.contains("BEGIN CERTIFICATE"));
    assert!(bundle.panel_client.key.contains("BEGIN PRIVATE KEY"));
    // Leaf + CA chain: two certificate blocks in the agent server PEM.
    assert_eq!(bundle.agent_server.cert.matches("BEGIN CERTIFICATE").count(), 2);
}

#[test]
fn per_server_material_is_isolated() {
    use rcgen::{CertificateParams, KeyPair};
    // Two servers → two independent CAs.
    let a = generate_server_mtls(&["10.0.0.1".into()]).unwrap();
    let b = generate_server_mtls(&["10.0.0.2".into()]).unwrap();
    assert_ne!(a.ca_cert, b.ca_cert, "each server must get its own CA");
    assert_ne!(a.ca_key, b.ca_key);
    assert_ne!(a.panel_key, b.panel_key, "each server has its own panel key");
    assert_ne!(a.agent_key, b.agent_key, "each server has its own agent key");
    // Every field is real PEM.
    for pem in [
        &a.ca_cert,
        &a.ca_key,
        &a.panel_cert,
        &a.panel_key,
        &a.agent_cert,
        &a.agent_key,
    ] {
        assert!(pem.contains("BEGIN"));
    }
    // Server A's panel cert chains to A's CA, not B's (isolation): the
    // chain embeds A's CA, and A's CA reloads only with A's key.
    assert!(a.panel_cert.ends_with(&a.ca_cert));
    assert!(!a.panel_cert.ends_with(&b.ca_cert));
    // B's CA cannot be reconstructed with A's CA key (different keypair).
    let params_b = CertificateParams::from_ca_cert_pem(&b.ca_cert).unwrap();
    let key_a = KeyPair::from_pem(&a.ca_key).unwrap();
    let rebuilt = params_b.self_signed(&key_a).unwrap();
    assert_ne!(rebuilt.pem(), b.ca_cert, "B's CA must not be forgeable with A's key");
}

#[test]
fn one_ca_signs_repeated_leaf_bundles() {
    let ca = generate_ca().unwrap();
    assert!(ca.cert_pem.contains("BEGIN CERTIFICATE"));
    assert!(ca.key_pem.contains("BEGIN PRIVATE KEY"));
    let first = sign_leaves(&ca.cert_pem, &ca.key_pem, &["openoxide-agent".into()]).unwrap();
    let second = sign_leaves(&ca.cert_pem, &ca.key_pem, &["openoxide-agent".into()]).unwrap();
    // Same persisted CA is embedded in both bundles' chains.
    assert_eq!(first.ca_cert, ca.cert_pem);
    assert_eq!(second.ca_cert, ca.cert_pem);
    assert!(first.agent_server.cert.ends_with(&ca.cert_pem));
    assert!(second.panel_client.cert.ends_with(&ca.cert_pem));
    // Fresh leaf keys each call.
    assert_ne!(first.agent_server.key, second.agent_server.key);
}
