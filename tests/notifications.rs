use app::models::{NotificationChannel, User};
use app::services::notifications::{NotificationChannelConfig, probe_channel, send_alert};
use laravel::model::create;
use laravel::testing::prelude::*;
use testcontainers::{
    GenericImage, ImageExt,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[laravel::test]
async fn testcontainer_real_smtp_notification_channel_works(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Notification Container Tester",
        email: "notif-container@example.com",
        password: "password123",
    })
    .await?;

    let smtp_script = r#"
const net = require('net');
const server = net.createServer((sock) => {
  sock.write('220 openoxide-smtp.local ESMTP ready\r\n');
  sock.on('data', (chunk) => {
    const cmd = chunk.toString().trim().toUpperCase();
    if (cmd.startsWith('EHLO') || cmd.startsWith('HELO')) {
      sock.write('250-openoxide-smtp.local\r\n250 SIZE 35882577\r\n');
    } else if (cmd === 'DATA') {
      sock.write('354 go\r\n');
    } else if (cmd.startsWith('QUIT')) {
      sock.write('221 Bye\r\n');
      sock.end();
    } else {
      sock.write('250 OK\r\n');
    }
  });
});
server.listen(1025, '0.0.0.0', () => console.log('smtp listening on 1025'));
"#;

    let container = GenericImage::new("node", "22-alpine")
        .with_exposed_port(1025.tcp())
        .with_wait_for(WaitFor::message_on_stdout("smtp listening on 1025"))
        .with_cmd(["node", "-e", smtp_script])
        .start()
        .await
        .expect("smtp container should start");

    let smtp_port = container.get_host_port_ipv4(1025).await.unwrap();

    // 1. Raw probe against real containerized SMTP server
    app.post("/notification-channels/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "kind": "smtp",
            "config": {
                "smtp_host": "127.0.0.1",
                "smtp_port": smtp_port,
                "encryption": "none",
                "from_address": "alerts@openoxide.local",
                "to_addresses": "ops@openoxide.local",
            }
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    // 2. Store notification channel
    app.post("/notification-channels")
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "container-smtp",
            "kind": "smtp",
            "is_default": true,
            "config": {
                "smtp_host": "127.0.0.1",
                "smtp_port": smtp_port,
                "encryption": "none",
                "from_address": "alerts@openoxide.local",
                "to_addresses": "ops@openoxide.local",
            }
        }))
        .await
        .assert_redirect_to("/notification-channels");

    let channel = NotificationChannel::query()
        .filter(NotificationChannel::user_id.eq(user.id))
        .first()
        .await?
        .expect("notification channel should be created");

    assert_eq!(channel.kind, "smtp");
    assert_eq!(channel.name, "container-smtp");

    // 3. Saved channel probe against real container
    app.post(format!("/notification-channels/{}/test", channel.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    let updated = NotificationChannel::find(channel.id).await?.unwrap();
    assert_eq!(updated.last_test_status.as_deref(), Some("succeeded"));

    // 4. Update channel
    app.patch(format!("/notification-channels/{}", channel.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "container-smtp-updated",
            "kind": "smtp",
            "is_default": false,
            "config": {
                "smtp_host": "127.0.0.1",
                "smtp_port": smtp_port,
                "encryption": "none",
                "from_address": "alerts@openoxide.local",
                "to_addresses": "ops@openoxide.local",
            }
        }))
        .await
        .assert_redirect_to("/notification-channels");

    let renamed = NotificationChannel::find(channel.id).await?.unwrap();
    assert_eq!(renamed.name, "container-smtp-updated");

    // 5. Delete channel
    app.delete(format!("/notification-channels/{}", channel.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/notification-channels");

    assert!(NotificationChannel::find(channel.id).await?.is_none());

    Ok(())
}

/// Accepts one SMTP conversation and returns the message it was given.
async fn smtp_sink() -> (u16, tokio::task::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let port = listener.local_addr().expect("a local address").port();
    let received = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.expect("a connection");
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let (mut data, mut message) = (false, String::new());
        write.write_all(b"220 sink\r\n").await.expect("a greeting");
        while let Ok(Some(line)) = lines.next_line().await {
            let reply: &[u8] = match (data, line.as_str()) {
                (true, ".") => {
                    data = false;
                    b"250 queued\r\n"
                }
                (true, _) => {
                    message.push_str(&line);
                    message.push('\n');
                    continue;
                }
                (false, "DATA") => {
                    data = true;
                    b"354 go\r\n"
                }
                (false, "QUIT") => break,
                (false, _) => b"250 ok\r\n",
            };
            write.write_all(reply).await.expect("a reply");
        }
        message
    });

    (port, received)
}

#[laravel::test]
async fn smtp_channels_deliver_alerts(_app: Application) -> laravel::Result<()> {
    let (port, received) = smtp_sink().await;
    let config = NotificationChannelConfig {
        smtp_host: Some("127.0.0.1".into()),
        smtp_port: Some(i32::from(port)),
        encryption: Some("none".into()),
        from_address: Some("panel@example.test".into()),
        to_addresses: Some("ops@example.test".into()),
        ..Default::default()
    };

    send_alert("smtp", &config, "Deployment failed", "web is down")
        .await
        .expect("the alert is sent");

    let message = received.await.expect("the sink finishes");
    assert!(message.contains("Subject: Deployment failed"));
    assert!(message.contains("web is down"));

    Ok(())
}

#[laravel::test]
async fn the_edit_form_receives_settings_but_never_secrets(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/notification-channels")
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "ops",
            "kind": "smtp",
            "config": { "smtp_host": "mail.example.test", "from_address": "alerts@example.test", "to_addresses": "ops@example.test", "password": "hunter2" },
        }))
        .await
        .assert_redirect_to("/notification-channels");

    app.get("/notification-channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("channels.0.config.smtp_host", "mail.example.test")
        .equals("channels.0.config.password", serde_json::Value::Null);

    Ok(())
}

/// A plaintext server offering `AUTH PLAIN` that accepts only `ops` / `hunter2`. Returns every
/// line it was sent.
async fn smtp_server_with_auth() -> (u16, tokio::sync::mpsc::UnboundedReceiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let port = listener.local_addr().expect("a local address").port();
    let (sent, received) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            let mut data = false;
            write.write_all(b"220 sink\r\n").await.expect("a greeting");
            while let Ok(Some(line)) = lines.next_line().await {
                let _ = sent.send(line.clone());
                let reply: &[u8] = match line.as_str() {
                    "." => {
                        data = false;
                        b"250 queued\r\n"
                    }
                    _ if data => continue,
                    "DATA" => {
                        data = true;
                        b"354 go\r\n"
                    }
                    "QUIT" => break,
                    // base64 of "\0ops\0hunter2"
                    "AUTH PLAIN AG9wcwBodW50ZXIy" => b"235 welcome\r\n",
                    other if other.starts_with("AUTH") => b"535 bad credentials\r\n",
                    other if other.starts_with("EHLO") => b"250-sink\r\n250 AUTH PLAIN\r\n",
                    _ => b"250 ok\r\n",
                };
                write.write_all(reply).await.expect("a reply");
            }
        }
    });

    (port, received)
}

fn smtp(port: u16, password: &str) -> NotificationChannelConfig {
    NotificationChannelConfig {
        smtp_host: Some("127.0.0.1".into()),
        smtp_port: Some(i32::from(port)),
        encryption: Some("none".into()),
        username: Some("ops".into()),
        password: Some(password.into()),
        from_address: Some("panel@example.test".into()),
        from_name: Some("Panel Alerts".into()),
        to_addresses: Some("ops@example.test".into()),
        ..Default::default()
    }
}

fn drain(received: &mut tokio::sync::mpsc::UnboundedReceiver<String>) -> Vec<String> {
    std::iter::from_fn(|| received.try_recv().ok()).collect()
}

#[laravel::test]
async fn an_smtp_test_signs_in_and_sends_a_message(_app: Application) -> laravel::Result<()> {
    let (port, mut received) = smtp_server_with_auth().await;

    probe_channel("smtp", &smtp(port, "hunter2"))
        .await
        .expect("the test passes");

    let lines = drain(&mut received);
    assert!(lines.iter().any(|line| line.starts_with("AUTH PLAIN")));
    assert!(lines.iter().any(|line| line.starts_with("RCPT TO:<ops@example.test>")));
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Panel Alerts") && line.starts_with("From:"))
    );
    Ok(())
}

#[laravel::test]
async fn an_smtp_test_fails_on_a_wrong_password(_app: Application) -> laravel::Result<()> {
    let (port, _received) = smtp_server_with_auth().await;

    let error = probe_channel("smtp", &smtp(port, "wrong")).await.unwrap_err();

    assert!(error.contains("535"), "{error}");
    Ok(())
}

#[laravel::test]
async fn starttls_never_falls_back_to_plaintext(_app: Application) -> laravel::Result<()> {
    let (port, mut received) = smtp_server_with_auth().await;

    for encryption in [Some("starttls".to_string()), None] {
        let config = NotificationChannelConfig {
            encryption,
            ..smtp(port, "hunter2")
        };
        send_alert("smtp", &config, "Deployment failed", "web is down")
            .await
            .expect_err("the server offers no TLS");
    }

    let lines = drain(&mut received);
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("AUTH") || line.starts_with("MAIL")),
        "{lines:?}"
    );
    Ok(())
}

#[laravel::test]
async fn switching_slack_between_webhook_and_bot_drops_the_other_secret(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/notification-channels")
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "slack",
            "kind": "slack",
            "config": { "webhook_url": "https://hooks.slack.test/services/a" },
        }))
        .await
        .assert_redirect_to("/notification-channels");
    let channel = NotificationChannel::query().first().await?.expect("channel");
    let patch = async |config: serde_json::Value| {
        app.patch(format!("/notification-channels/{}", channel.id))
            .acting_as(&user)
            .json(serde_json::json!({ "name": "slack", "kind": "slack", "config": config }))
            .await
            .assert_redirect_to("/notification-channels");
        NotificationChannel::find_or_fail(channel.id)
            .await
            .map(|channel| channel.config_encrypted.clone())
    };

    let bot = patch(serde_json::json!({ "bot_token": "xoxb-1", "channel_id": "C1" })).await?;
    assert_eq!(bot.webhook_url, None);
    assert_eq!(bot.bot_token.as_deref(), Some("xoxb-1"));

    let kept = patch(serde_json::json!({ "channel_id": "C2" })).await?;
    assert_eq!(kept.bot_token.as_deref(), Some("xoxb-1"));

    let webhook = patch(serde_json::json!({ "webhook_url": "https://hooks.slack.test/services/b" })).await?;
    assert_eq!(webhook.bot_token, None);
    assert_eq!(webhook.channel_id, None);

    Ok(())
}

#[laravel::test]
async fn optional_secrets_are_kept_when_blank_and_dropped_when_cleared(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let save = |name: &str, kind: &str, config: serde_json::Value| serde_json::json!({ "name": name, "kind": kind, "config": config });
    let ntfy = serde_json::json!({ "server_url": "https://ntfy.test", "topic": "ops", "access_token": "tk_1" });
    let custom = serde_json::json!({
        "webhook_url": "https://hooks.test/in",
        "headers": [{ "key": "Authorization", "value": "Bearer 1" }],
    });
    for body in [save("ntfy", "ntfy", ntfy), save("custom", "custom", custom)] {
        app.post("/notification-channels")
            .acting_as(&user)
            .json(body)
            .await
            .assert_redirect_to("/notification-channels");
    }
    let saved = async |name: &str| {
        NotificationChannel::query()
            .filter(NotificationChannel::name.eq(name))
            .first()
            .await
            .map(|channel| channel.expect("channel"))
    };
    let patch = async |id: u64, body: serde_json::Value| {
        app.patch(format!("/notification-channels/{id}"))
            .acting_as(&user)
            .json(body)
            .await
            .assert_redirect_to("/notification-channels");
    };
    let (ntfy, custom) = (saved("ntfy").await?, saved("custom").await?);
    let blank_ntfy = serde_json::json!({ "server_url": "https://ntfy.test", "topic": "ops" });
    let header = |clear: bool| serde_json::json!({ "headers": [{ "key": "Authorization", "clear": clear }] });

    patch(ntfy.id, save("ntfy", "ntfy", blank_ntfy.clone())).await;
    patch(custom.id, save("custom", "custom", header(false))).await;
    assert_eq!(
        saved("ntfy").await?.config_encrypted.access_token.as_deref(),
        Some("tk_1")
    );
    let headers = saved("custom")
        .await?
        .config_encrypted
        .headers
        .clone()
        .unwrap_or_default();
    assert_eq!(headers[0].value.as_deref(), Some("Bearer 1"));

    let mut cleared = blank_ntfy;
    cleared["clear_secrets"] = serde_json::json!(["access_token"]);
    patch(ntfy.id, save("ntfy", "ntfy", cleared)).await;
    patch(custom.id, save("custom", "custom", header(true))).await;
    assert_eq!(saved("ntfy").await?.config_encrypted.access_token, None);
    let custom = saved("custom").await?;
    assert_eq!(
        custom
            .config_encrypted
            .headers
            .as_ref()
            .and_then(|h| h[0].value.clone()),
        None
    );
    assert_eq!(
        custom.config_encrypted.webhook_url.as_deref(),
        Some("https://hooks.test/in")
    );

    Ok(())
}
