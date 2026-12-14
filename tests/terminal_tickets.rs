//! Terminal tickets: random, short-lived, and redeemable on `/ws/terminal` only by the signed-in user
//! they were issued to, from the panel's own origin.

mod support;

use std::time::Duration;

use app::models::{Server, User};
use app::services::terminal;
use futures_util::{SinkExt, StreamExt};
use host_runner::service::HostConfig;
use laravel::context::Context;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use support::{eventually, spawn_host, tunnel_listener, wait_until_live};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// Serves the whole application on a real socket, which a WebSocket upgrade needs.
async fn serve_panel(app: &Application) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let router = app.clone().into_router();
    let context = Context::current().expect("tests run inside the application");
    tokio::spawn(context.scope(async move { axum::serve(listener, router).await }));
    address
}

/// Signs in over the socket and returns the `Cookie` header a browser would then send.
async fn sign_in(panel: &str, email: &str) -> String {
    let body = format!("email={email}&password=password123");
    let request = format!(
        "POST /login HTTP/1.1\r\nHost: {panel}\r\nOrigin: http://{panel}\r\nSec-Fetch-Site: same-origin\r\n\
         Content-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let mut stream = TcpStream::connect(panel).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).await.unwrap();

    response
        .lines()
        .filter_map(|line| line.split_once(": "))
        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .filter_map(|(_, cookie)| cookie.split(';').next())
        .collect::<Vec<_>>()
        .join("; ")
}

fn upgrade_request(
    panel: &str,
    ticket: &str,
    cookie: &str,
    origin: &str,
) -> tokio_tungstenite::tungstenite::handshake::client::Request {
    let mut request = format!("ws://{panel}/ws/terminal?ticket={ticket}")
        .into_client_request()
        .unwrap();
    request.headers_mut().insert("cookie", cookie.parse().unwrap());
    request.headers_mut().insert("origin", origin.parse().unwrap());
    request
}

#[laravel::test]
async fn a_ticket_attaches_only_its_owner_from_the_panel_and_expires_unclaimed(
    app: Application,
) -> laravel::Result<()> {
    let owner = create!(User {
        name: "Ticket Owner",
        email: "ticket-owner@example.com",
        password: "password123",
    })
    .await?;
    let other = create!(User {
        name: "Other User",
        email: "ticket-other@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: owner.id,
        name: "ticket-terminal",
        host: "192.168.56.22",
    })
    .await?;
    update!(server {
        agent_token: Some("s3cret")
    })
    .await?;
    let _power_off = spawn_host(
        tunnel_listener().await,
        format!("{}.s3cret", server.id),
        "ticket-1",
        HostConfig {
            allow_shell: true,
            ..Default::default()
        },
    );
    let server = wait_until_live(server.id).await;

    let (ticket, _) = terminal::open_session(&server, owner.id, 80, 24, Some("sh"))
        .await
        .unwrap();
    assert_eq!(ticket.len(), 40);
    assert!(ticket.chars().all(|c| c.is_ascii_alphanumeric()));
    let url = format!("/ws/terminal?ticket={ticket}");

    let guest = app
        .get(&url)
        .header("host", "panel.test")
        .header("origin", "http://panel.test")
        .await;
    guest.assert_redirect_to("/login");
    app.get(&url)
        .acting_as(&other)
        .header("host", "panel.test")
        .header("origin", "http://panel.test")
        .await
        .assert_forbidden();
    app.get(&url)
        .acting_as(&owner)
        .header("host", "panel.test")
        .await
        .assert_forbidden();
    app.get(&url)
        .acting_as(&owner)
        .header("host", "panel.test")
        .header("origin", "http://evil.panel.test")
        .await
        .assert_forbidden();
    app.get("/ws/terminal?ticket=term-1-1700000000000")
        .acting_as(&owner)
        .header("host", "panel.test")
        .header("origin", "http://panel.test")
        .await
        .assert_forbidden();
    assert!(
        terminal::is_issued_to(&ticket, owner.id),
        "a refusal must not burn the ticket"
    );

    let panel = serve_panel(&app).await;
    let cookie = sign_in(&panel, "ticket-owner@example.com").await;
    let origin = format!("http://{panel}");
    assert!(
        connect_async(upgrade_request(&panel, &ticket, &cookie, "http://evil.test"))
            .await
            .is_err()
    );

    let (mut socket, _) = connect_async(upgrade_request(&panel, &ticket, &cookie, &origin))
        .await
        .expect("the owner's browser attaches");
    socket
        .send(Message::Binary(b"echo sum-$((6*7))-end\n".to_vec().into()))
        .await
        .unwrap();
    let mut seen = String::new();
    while !seen.contains("sum-42-end") {
        let frame = tokio::time::timeout(Duration::from_secs(20), socket.next())
            .await
            .expect("terminal output")
            .expect("open socket")
            .expect("frame");
        if let Message::Binary(bytes) = frame {
            seen.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    assert!(!terminal::is_issued_to(&ticket, owner.id), "a ticket is single-use");

    let (abandoned, _) = terminal::open_session(&server, owner.id, 80, 24, Some("sh"))
        .await
        .unwrap();
    tokio::time::pause();
    tokio::time::advance(terminal::TICKET_TTL - Duration::from_secs(1)).await;
    assert!(terminal::is_issued_to(&abandoned, owner.id));
    tokio::time::advance(Duration::from_secs(2)).await;
    tokio::time::resume();
    eventually("the abandoned ticket is reaped", || async {
        !terminal::is_issued_to(&abandoned, owner.id)
    })
    .await;
    Ok(())
}
