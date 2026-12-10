//! Mutual TLS on both transports: the host accepts only panels whose certificate the panel CA signed,
//! and the panel accepts only hosts it signed. Missing and foreign certificates are refused.
mod common;
use agent_grpc::client::{connect_direct, connect_direct_mtls, read_hello};
use agent_grpc::tls::{ClientMtls, TunnelAcceptor};
use agent_grpc::v1::AgentInfoRequest;
use agent_grpc::{AgentServiceClient, AgentServiceServer};
use common::sandbox;
use host_runner::service::{HostConfig, HostService};
use host_runner::tls::server_tls_config;
use host_runner::tunnel::{self, TunnelConfig, TunnelMtls};
use platform::utils::mtls::{Pem, agent_identity, generate_ca, sign_agent_leaf, sign_panel_identity};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tonic::transport::{Certificate, ClientTlsConfig, Endpoint};

struct Pki {
    ca_cert: String,
    agent: Pem,
    panel: Pem,
}

fn pki(server_id: i64) -> Pki {
    let ca = generate_ca().unwrap();
    let sans = ["127.0.0.1".to_string()];
    Pki {
        agent: sign_agent_leaf(&ca.cert_pem, &ca.key_pem, server_id, &sans).unwrap(),
        panel: sign_panel_identity(&ca.cert_pem, &ca.key_pem, &sans).unwrap(),
        ca_cert: ca.cert_pem,
    }
}

fn service() -> (Arc<HostService>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let sandbox = sandbox(64 << 20, dir.path());
    let store = host_runner::modules::ModuleStore::open(dir.path().join("m"), sandbox.clone()).unwrap();
    let config = HostConfig {
        instance_id: "mtls-host".into(),
        ..Default::default()
    };
    (Arc::new(HostService::new(store, sandbox, config)), dir)
}

// ---- direct gRPC ------------------------------------------------------------------------------

/// Serves the host on a loopback port exactly as `main.rs` does when the TLS variables are set.
async fn direct_host(pki: &Pki) -> (String, tempfile::TempDir) {
    let (svc, dir) = service();
    let file = |name: &str, body: &str| {
        let path = dir.path().join(name);
        std::fs::write(&path, body).unwrap();
        path.to_string_lossy().into_owned()
    };
    let (cert, key, ca) = (
        file("agent.crt", &pki.agent.cert),
        file("agent.key", &pki.agent.key),
        file("ca.crt", &pki.ca_cert),
    );
    let tls = server_tls_config(&cert, &key, Some(&ca)).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        tonic::transport::Server::builder()
            .tls_config(tls)
            .unwrap()
            .add_service(AgentServiceServer::from_arc(svc))
            .serve_with_incoming(tokio_stream::wrappers::TcpListenerStream::new(listener))
            .await
    });
    (format!("https://{addr}"), dir)
}

fn client_mtls(ca: &str, identity: &Pem) -> ClientMtls {
    ClientMtls {
        ca_pem: ca.into(),
        cert_pem: identity.cert.clone(),
        key_pem: identity.key.clone(),
        domain: None,
    }
}

async fn info(client: &mut agent_grpc::client::Client) -> Result<String, tonic::Status> {
    client
        .get_agent_info(AgentInfoRequest::default())
        .await
        .map(|r| r.into_inner().instance_id)
}

/// Whether dialing and calling the host fails (the handshake may only surface on the first RPC).
async fn refused(endpoint: &str, mtls: &ClientMtls) -> bool {
    match connect_direct_mtls(endpoint, None, mtls).await {
        Err(_) => true,
        Ok(mut client) => info(&mut client).await.is_err(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn direct_grpc_accepts_a_panel_certificate_signed_by_the_ca() {
    let p = pki(7);
    let (endpoint, _dir) = direct_host(&p).await;
    let mut client = connect_direct_mtls(&endpoint, None, &client_mtls(&p.ca_cert, &p.panel))
        .await
        .unwrap();
    assert_eq!(info(&mut client).await.unwrap(), "mtls-host");
}

#[tokio::test(flavor = "multi_thread")]
async fn direct_grpc_rejects_clients_without_or_with_untrusted_certificates() {
    let p = pki(7);
    let (endpoint, _dir) = direct_host(&p).await;

    // No client certificate at all: trusts the host but cannot authenticate.
    let channel = Endpoint::from_shared(endpoint.clone())
        .unwrap()
        .tls_config(ClientTlsConfig::new().ca_certificate(Certificate::from_pem(&p.ca_cert)))
        .unwrap()
        .connect_timeout(Duration::from_secs(5))
        .connect()
        .await;
    let rejected = match channel {
        Err(_) => true,
        Ok(channel) => AgentServiceClient::new(channel)
            .get_agent_info(AgentInfoRequest::default())
            .await
            .is_err(),
    };
    assert!(rejected, "a client without a certificate must be refused");

    // A certificate from some other CA.
    let stranger = pki(7);
    assert!(
        refused(&endpoint, &client_mtls(&p.ca_cert, &stranger.panel)).await,
        "a client certificate from an untrusted CA must be refused"
    );

    // The panel also refuses a host whose certificate is not from its CA.
    assert!(
        refused(&endpoint, &client_mtls(&stranger.ca_cert, &p.panel)).await,
        "a host certificate from an untrusted CA must be refused"
    );

    // Plaintext never reaches the service.
    let plain = endpoint.replacen("https://", "http://", 1);
    let rejected = match connect_direct(&plain, None).await {
        Err(_) => true,
        Ok(mut c) => info(&mut c).await.is_err(),
    };
    assert!(rejected, "plaintext must be refused");
}

// ---- dial-out tunnel --------------------------------------------------------------------------

struct Panel {
    addr: String,
    /// One result per accepted connection: the verified identities, or why the handshake failed.
    results: tokio::sync::mpsc::UnboundedReceiver<Result<(Vec<String>, String), String>>,
}

/// A panel tunnel listener that requires client certificates, like `grpc::serve_tunnels_with`.
async fn panel(pki: &Pki) -> Panel {
    let acceptor = TunnelAcceptor::new(&pki.ca_cert, &pki.panel.cert, &pki.panel.key).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let (tx, results) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let (acceptor, tx) = (acceptor.clone(), tx.clone());
            tokio::spawn(async move {
                let outcome = async {
                    let (tls, names) = acceptor.accept(tcp).await.map_err(|e| e.to_string())?;
                    let hello = read_hello(tls).await.map_err(|e| e.to_string())?;
                    let mut client = hello.accept().await.map_err(|e| e.to_string())?;
                    let id = info(&mut client).await.map_err(|e| e.to_string())?;
                    Ok((names, id))
                }
                .await;
                let _ = tx.send(outcome);
            });
        }
    });
    Panel { addr, results }
}

fn dial(panel_addr: &str, mtls: TunnelMtls) -> tokio::task::JoinHandle<()> {
    let (svc, dir) = service();
    let cfg = TunnelConfig {
        panel_addr: panel_addr.to_string(),
        token: "7.s3cret".into(),
        instance_id: "mtls-host".into(),
        tls: true,
        mtls: Some(mtls),
    };
    tokio::spawn(async move {
        let _keep = dir;
        tunnel::run(cfg, svc, std::future::pending()).await
    })
}

async fn next(panel: &mut Panel) -> Result<(Vec<String>, String), String> {
    tokio::time::timeout(Duration::from_secs(10), panel.results.recv())
        .await
        .expect("no tunnel attempt reached the panel")
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn tunnel_mtls_succeeds_and_exposes_the_agents_verified_identity() {
    let p = pki(7);
    let mut panel = panel(&p).await;
    let task = dial(
        &panel.addr,
        TunnelMtls {
            ca_pem: p.ca_cert.clone(),
            identity: Some((p.agent.cert.clone(), p.agent.key.clone())),
            server_name: None,
        },
    );
    let (names, instance) = next(&mut panel).await.unwrap();
    assert!(names.contains(&agent_identity(7)), "{names:?}");
    assert_eq!(instance, "mtls-host");
    task.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn tunnel_mtls_rejects_hosts_without_or_with_untrusted_client_certificates() {
    let p = pki(7);
    let stranger = pki(7);
    let mut panel = panel(&p).await;

    // Trusts the panel but presents no certificate.
    let anonymous = dial(
        &panel.addr,
        TunnelMtls {
            ca_pem: p.ca_cert.clone(),
            identity: None,
            server_name: None,
        },
    );
    assert!(
        next(&mut panel).await.is_err(),
        "a host without a client certificate must be refused"
    );
    anonymous.abort();

    // Presents a certificate signed by a different CA.
    let forged = dial(
        &panel.addr,
        TunnelMtls {
            ca_pem: p.ca_cert.clone(),
            identity: Some((stranger.agent.cert.clone(), stranger.agent.key.clone())),
            server_name: None,
        },
    );
    assert!(
        next(&mut panel).await.is_err(),
        "an untrusted client certificate must be refused"
    );
    forged.abort();

    // A host that does not trust the panel's CA never completes the handshake either.
    let suspicious = dial(
        &panel.addr,
        TunnelMtls {
            ca_pem: stranger.ca_cert.clone(),
            identity: Some((p.agent.cert.clone(), p.agent.key.clone())),
            server_name: None,
        },
    );
    assert!(
        next(&mut panel).await.is_err(),
        "the host must refuse an untrusted panel certificate"
    );
    suspicious.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_mtls_tunnel_is_redialed_with_a_fresh_handshake() {
    let p = pki(7);
    let mut panel = panel(&p).await;
    let task = dial(
        &panel.addr,
        TunnelMtls {
            ca_pem: p.ca_cert.clone(),
            identity: Some((p.agent.cert.clone(), p.agent.key.clone())),
            server_name: None,
        },
    );
    // The panel helper drops each link right after one RPC, so the host must come back by itself.
    for attempt in 1..=3 {
        let (names, instance) = tokio::time::timeout(Duration::from_secs(15), next(&mut panel))
            .await
            .unwrap_or_else(|_| panic!("host never redialed (attempt {attempt})"))
            .unwrap();
        assert!(names.contains(&agent_identity(7)));
        assert_eq!(instance, "mtls-host");
    }
    assert!(!task.is_finished(), "the redial loop never exits");
    task.abort();
}
