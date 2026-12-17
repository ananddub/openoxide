use std::time::Duration;

use app::services::mail::send_smtp;
use app::services::notifications::NotificationChannelConfig;
use serde_json::json;
use tokio::net::TcpListener;

/// A mail server that accepts connections and never greets, like a paused container.
async fn silent_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((socket, _)) = listener.accept().await {
            held.push(socket);
        }
    });

    port
}

fn channel(port: u16) -> NotificationChannelConfig {
    serde_json::from_value(json!({
        "smtp_host": "127.0.0.1",
        "smtp_port": port,
        "encryption": "none",
        "from_address": "openoxide@example.test",
        "to_addresses": "owner@example.test",
    }))
    .unwrap()
}

#[tokio::test(start_paused = true)]
async fn an_smtp_server_that_never_greets_fails_the_alert_instead_of_hanging() {
    let port = silent_server().await;

    let sent = tokio::time::timeout(
        Duration::from_secs(60),
        send_smtp(&channel(port), "Backup finished", "done"),
    )
    .await;

    let error = sent.expect("the alert hung past its deadline").unwrap_err();
    assert!(error.contains("did not answer in time"), "{error}");
}
