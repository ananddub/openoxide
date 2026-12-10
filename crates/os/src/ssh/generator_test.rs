use super::*;

#[test]
fn generates_an_ed25519_keypair() {
    let (private_key, public_key) = generate_keypair("ed25519").expect("generation");

    assert!(private_key.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
    assert!(private_key.ends_with("-----END OPENSSH PRIVATE KEY-----\n"));
    assert!(public_key.starts_with("ssh-ed25519 "));
}

#[test]
fn the_key_type_is_case_insensitive() {
    assert!(generate_keypair("ED25519").is_ok());
    assert!(generate_keypair("Ed25519").is_ok());
}

#[test]
fn rejects_an_unknown_key_type() {
    let error = generate_keypair("dsa").expect_err("dsa is not supported");

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(
        error.to_string().contains("dsa"),
        "the message should name the rejected type: {error}"
    );
}

#[test]
fn every_keypair_is_distinct() {
    let (first, _) = generate_keypair("ed25519").unwrap();
    let (second, _) = generate_keypair("ed25519").unwrap();

    assert_ne!(first, second, "keys must not be reused between calls");
}

#[test]
fn the_generated_key_round_trips_through_the_parser() {
    // Proves the output really is valid OpenSSH format rather than merely
    // looking like it.
    let (private_key, public_key) = generate_keypair("ed25519").unwrap();

    let parsed = PrivateKey::from_openssh(&private_key).expect("private key should parse");
    assert_eq!(
        parsed.public_key().to_openssh().unwrap(),
        public_key,
        "the public key must match the one derived from the private key"
    );
}

/// RSA-4096 takes roughly a second, so it is kept out of the default run.
#[test]
#[ignore = "slow: RSA-4096 key generation"]
fn generates_an_rsa_keypair() {
    let (private_key, public_key) = generate_keypair("rsa").expect("generation");

    assert!(private_key.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
    assert!(public_key.starts_with("ssh-rsa "));

    let parsed = PrivateKey::from_openssh(&private_key).unwrap();
    assert!(matches!(parsed.algorithm(), Algorithm::Rsa { .. }));
}
