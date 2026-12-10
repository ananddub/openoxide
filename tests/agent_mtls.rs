//! The panel's tunnel listener demands CA-signed client certificates on top of the bearer token, and
//! the certificate must name the same server the token does.

mod support;

use std::time::Duration;

use agent_grpc::tls::TunnelAcceptor;
use app::models::{Server, User};
use app::services::agent::mtls;
use host_runner::service::HostConfig;
use host_runner::tunnel::TunnelMtls;
use laravel::model::create;
use laravel::testing::prelude::*;
use platform::utils::mtls::{generate_ca, sign_agent_leaf, sign_panel_identity};
use support::{mtls_tunnel_listener, spawn_host_with, wait_until_live};

async fn server(name: &str) -> laravel::Result<Server> {
    let user = create!(User {
        name: name,
        email: format!("{name}@example.com").as_str(),
        password: "password123",
    })
    .await?;
    create!(Server {
        user_id: user.id,
        name: name,
        host: "127.0.0.1",
        agent_token: Some("s3cret"),
    })
    .await
}

struct Ca {
    cert: String,
    key: String,
}

fn acceptor(ca: &Ca) -> TunnelAcceptor {
    let panel = sign_panel_identity(&ca.cert, &ca.key, &["127.0.0.1".into()]).unwrap();
    TunnelAcceptor::new(&ca.cert, &panel.cert, &panel.key).unwrap()
}

fn host_identity(ca: &Ca, server_id: i64) -> TunnelMtls {
    let leaf = sign_agent_leaf(&ca.cert, &ca.key, server_id, &[]).unwrap();
    TunnelMtls {
        ca_pem: ca.cert.clone(),
        identity: Some((leaf.cert, leaf.key)),
        server_name: None,
    }
}

fn ca() -> Ca {
    let ca = generate_ca().unwrap();
    Ca {
        cert: ca.cert_pem,
        key: ca.key_pem,
    }
}

#[laravel::test]
async fn a_host_with_a_ca_signed_certificate_for_its_own_server_connects(_app: Application) -> laravel::Result<()> {
    let server = server("mtls-ok").await?;
    let ca = ca();
    let panel_addr = mtls_tunnel_listener(acceptor(&ca)).await;
    let _host = spawn_host_with(
        panel_addr,
        format!("{}.s3cret", server.id),
        "mtls-1",
        HostConfig::default(),
        Some(host_identity(&ca, server.id as i64)),
    );

    let live = wait_until_live(server.id).await;
    assert_eq!(live.agent_instance_id.as_deref(), Some("mtls-1"));
    Ok(())
}

#[laravel::test]
async fn a_valid_token_with_another_servers_certificate_is_refused(_app: Application) -> laravel::Result<()> {
    let server = server("mtls-mismatch").await?;
    let ca = ca();
    let panel_addr = mtls_tunnel_listener(acceptor(&ca)).await;
    let _host = spawn_host_with(
        panel_addr,
        format!("{}.s3cret", server.id),
        "mtls-2",
        HostConfig::default(),
        Some(host_identity(&ca, server.id as i64 + 1000)),
    );

    tokio::time::sleep(Duration::from_secs(2)).await;
    let current = Server::query().find_or_fail(server.id).await?;
    assert!(
        !app::services::agent::grpc::is_grpc_live(&current),
        "certificate names another server"
    );
    Ok(())
}

#[test]
fn provisioned_hosts_require_client_certificates_and_dial_with_them() {
    let env = mtls::host_env();
    for line in [
        "OPENOXIDE_TLS_CERT=/etc/openoxide/certs/agent.crt",
        "OPENOXIDE_TLS_KEY=/etc/openoxide/certs/agent.key",
        "OPENOXIDE_TLS_CLIENT_CA=/etc/openoxide/certs/ca.crt",
        "OPENOXIDE_TUNNEL_TLS=1",
        "OPENOXIDE_TUNNEL_CA=/etc/openoxide/certs/ca.crt",
        "OPENOXIDE_TUNNEL_CLIENT_CERT=/etc/openoxide/certs/agent.crt",
        "OPENOXIDE_TUNNEL_CLIENT_KEY=/etc/openoxide/certs/agent.key",
    ] {
        assert!(env.lines().any(|l| l == line), "missing {line}");
    }
    assert!(mtls::peer_matches(7, &["openoxide-agent-7".into()]));
    assert!(!mtls::peer_matches(7, &["openoxide-agent-8".into(), "other".into()]));
    assert!(!mtls::peer_matches(7, &[]));
}
