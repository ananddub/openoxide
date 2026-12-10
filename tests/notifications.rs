use app::models::{NotificationChannel, User};
use app::services::notifications::{NotificationChannelConfig, send_alert};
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
                "from_address": "alerts@openoxide.local",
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
            "config": { "smtp_host": "mail.example.test", "from_address": "alerts@example.test", "password": "hunter2" },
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
