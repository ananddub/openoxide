use oxos::ssh::generate_keypair;
use ssh_key::{Algorithm, PrivateKey};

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

#[test]
fn generates_a_2048_bit_rsa_keypair() {
    for key_type in ["rsa2048", "rsa"] {
        let (private_key, public_key) = generate_keypair(key_type).expect("generation");

        assert!(private_key.starts_with("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(public_key.starts_with("ssh-rsa "));
        // A 2048-bit public key encodes to about 372 characters.
        assert!((360..400).contains(&public_key.len()), "{}", public_key.len());

        let parsed = PrivateKey::from_openssh(&private_key).unwrap();
        assert!(matches!(parsed.algorithm(), Algorithm::Rsa { .. }));
    }
}

#[test]
fn rsa_4096_is_not_offered() {
    let error = generate_keypair("rsa4096").expect_err("4096-bit keys were removed");

    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}
