//! The panel CA signs per-server agent certificates and the panel identity; both verify against the CA only.

use platform::utils::mtls::{self, PanelPki, agent_identity, generate_ca, sign_agent_leaf, sign_panel_identity};
use rustls::RootCertStore;
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::ServerCertVerifier;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime, pem::PemObject};
use std::sync::Arc;

#[allow(deprecated)] // ring provider, as in production
fn verifier(ca_pem: &str) -> Arc<WebPkiServerVerifier> {
    let mut roots = RootCertStore::empty();
    for cert in CertificateDer::pem_slice_iter(ca_pem.as_bytes()) {
        roots.add(cert.unwrap()).unwrap();
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider)
        .build()
        .unwrap()
}

fn verify(ca_pem: &str, chain_pem: &str, name: &str) -> Result<(), rustls::Error> {
    let chain: Vec<_> = CertificateDer::pem_slice_iter(chain_pem.as_bytes())
        .map(Result::unwrap)
        .collect();
    let name = ServerName::try_from(name.to_string()).unwrap();
    verifier(ca_pem)
        .verify_server_cert(&chain[0], &chain[1..], &name, &[], UnixTime::now())
        .map(|_| ())
}

#[test]
fn agent_and_panel_certificates_chain_to_the_ca_and_nothing_else() {
    let ca = generate_ca().unwrap();
    let other = generate_ca().unwrap();
    let agent = sign_agent_leaf(
        &ca.cert_pem,
        &ca.key_pem,
        7,
        &["10.0.0.5".into(), "box.example.com".into()],
    )
    .unwrap();
    let panel = sign_panel_identity(&ca.cert_pem, &ca.key_pem, &["panel.example.com".into()]).unwrap();

    for name in [agent_identity(7).as_str(), "10.0.0.5", "box.example.com"] {
        verify(&ca.cert_pem, &agent.cert, name).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    verify(&ca.cert_pem, &panel.cert, "panel.example.com").unwrap();
    verify(&ca.cert_pem, &panel.cert, "openoxide-panel").unwrap();

    assert!(
        verify(&ca.cert_pem, &agent.cert, "evil.example.com").is_err(),
        "unlisted name"
    );
    assert!(
        verify(&other.cert_pem, &agent.cert, &agent_identity(7)).is_err(),
        "foreign CA"
    );
    assert!(
        verify(&other.cert_pem, &panel.cert, "openoxide-panel").is_err(),
        "foreign CA"
    );
}

#[test]
fn each_server_gets_its_own_identity_and_key() {
    let ca = generate_ca().unwrap();
    let a = sign_agent_leaf(&ca.cert_pem, &ca.key_pem, 1, &[]).unwrap();
    let b = sign_agent_leaf(&ca.cert_pem, &ca.key_pem, 2, &[]).unwrap();
    assert_ne!(a.key, b.key);
    verify(&ca.cert_pem, &a.cert, &agent_identity(1)).unwrap();
    assert!(verify(&ca.cert_pem, &a.cert, &agent_identity(2)).is_err());
}

#[test]
fn panel_pki_is_persisted_reused_and_reissues_only_the_panel_cert_when_names_change() {
    let dir = tempfile::tempdir().unwrap();
    let first = PanelPki::load_or_create(dir.path(), &["panel.example.com".into()]).unwrap();
    let again = PanelPki::load_or_create(dir.path(), &["panel.example.com".into()]).unwrap();
    assert_eq!(first.ca_cert, again.ca_cert);
    assert_eq!(first.ca_key, again.ca_key);
    assert_eq!(
        first.panel.cert, again.panel.cert,
        "unchanged names reuse the certificate"
    );

    let renamed = PanelPki::load_or_create(dir.path(), &["new.example.com".into()]).unwrap();
    assert_eq!(first.ca_cert, renamed.ca_cert, "the CA never rotates implicitly");
    assert_ne!(first.panel.cert, renamed.panel.cert);
    verify(&renamed.ca_cert, &renamed.panel.cert, "new.example.com").unwrap();

    use std::os::unix::fs::PermissionsExt;
    for file in ["ca.key", "panel.key"] {
        let mode = std::fs::metadata(dir.path().join(file)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "{file} must be owner-only");
    }
}

#[test]
fn certificates_are_long_lived_and_cover_the_local_names() {
    let ca = generate_ca().unwrap();
    let agent = sign_agent_leaf(&ca.cert_pem, &ca.key_pem, 3, &["10.1.2.3".into(), "10.1.2.3".into()]).unwrap();
    let panel = sign_panel_identity(&ca.cert_pem, &ca.key_pem, &[]).unwrap();

    for name in ["openoxide-host", "localhost", "127.0.0.1", "10.1.2.3"] {
        verify(&ca.cert_pem, &agent.cert, name).unwrap_or_else(|e| panic!("agent {name}: {e}"));
    }
    for name in ["openoxide-panel", "localhost", "127.0.0.1"] {
        verify(&ca.cert_pem, &panel.cert, name).unwrap_or_else(|e| panic!("panel {name}: {e}"));
    }

    // Valid a year back (skewed VM clocks) and for the whole next decade, but not forever.
    let chain: Vec<_> = CertificateDer::pem_slice_iter(agent.cert.as_bytes())
        .map(Result::unwrap)
        .collect();
    let name = ServerName::try_from("localhost".to_string()).unwrap();
    let at = |secs_from_now: i64| {
        let now = UnixTime::now().as_secs() as i64;
        UnixTime::since_unix_epoch(std::time::Duration::from_secs((now + secs_from_now) as u64))
    };
    let year = 365 * 24 * 3600;
    let v = verifier(&ca.cert_pem);
    let check = |offset: i64| v.verify_server_cert(&chain[0], &chain[1..], &name, &[], at(offset));
    assert!(check(-200 * 24 * 3600).is_ok(), "clock running months behind");
    assert!(check(9 * year).is_ok(), "still valid in nine years");
    assert!(check(40 * year).is_err(), "expires eventually");
}

/// #69: the load reads and writes files and, when another process has just won the publish
/// race, waits up to 50 × 100 ms. On a runtime thread that stalls every other task, so the
/// async form runs it on the blocking pool. A directory where `ca.crt` belongs makes the
/// publish fail, which sends the load through its whole retry loop.
#[tokio::test(flavor = "current_thread")]
async fn load_or_create_blocking_does_not_stall_the_runtime() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("ca.crt")).unwrap();
    let started = std::time::Instant::now();
    let load = mtls::load_or_create_blocking(dir.path().to_path_buf(), vec!["panel.example.com".into()]);
    let tick = async {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        started.elapsed()
    };
    let (loaded, waited) = tokio::join!(load, tick);
    assert!(loaded.is_err(), "a CA that cannot be published is an error");
    assert!(
        waited < std::time::Duration::from_secs(2),
        "the runtime waited {waited:?} on the CA load"
    );
}
