use app::models::{NotificationChannel, User};
use app::services::notification_providers::{RequestBody, build_request, validate};
use app::services::notifications::{
    Alert, CustomHeader, NotificationChannelConfig, NotificationEvent, NotificationEvents, dispatch_alert,
    probe_channel, send_alert,
};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::{Value, json};

fn alert<'a>(subject: &'a str, body: &'a str) -> Alert<'a> {
    Alert {
        event: Some(NotificationEvent::AppDeploy),
        subject,
        body,
    }
}

fn some(text: &str) -> Option<String> {
    Some(text.to_string())
}

fn json_body(kind: &str, cfg: &NotificationChannelConfig) -> (String, Value) {
    let request = build_request(kind, cfg, &alert("Deployed web", "All good <b>")).expect("a request");
    let RequestBody::Json(body) = request.body else {
        panic!("{kind} should send JSON");
    };

    (request.url, body)
}

#[test]
fn slack_webhooks_carry_the_channel_and_a_markdown_attachment() {
    let cfg = NotificationChannelConfig {
        webhook_url: some("https://hooks.slack.test/services/T/B/X"),
        channel: some("#ops"),
        ..Default::default()
    };
    let (url, body) = json_body("slack", &cfg);

    assert_eq!(url, "https://hooks.slack.test/services/T/B/X");
    assert_eq!(body["channel"], "#ops");
    assert_eq!(body["attachments"][0]["pretext"], "*Deployed web*");
    assert_eq!(body["attachments"][0]["text"], "All good <b>");
}

#[test]
fn telegram_posts_escaped_html_to_the_bot_api_with_an_optional_thread() {
    let mut cfg = NotificationChannelConfig {
        bot_token: some("123:abc"),
        chat_id: some("-100200"),
        ..Default::default()
    };
    let (url, body) = json_body("telegram", &cfg);
    assert_eq!(url, "https://api.telegram.org/bot123:abc/sendMessage");
    assert_eq!(body["chat_id"], "-100200");
    assert_eq!(body["parse_mode"], "HTML");
    assert_eq!(body["text"], "<b>Deployed web</b>\nAll good &lt;b&gt;");
    assert!(body.get("message_thread_id").is_none());

    cfg.message_thread_id = some("42");
    assert_eq!(json_body("telegram", &cfg).1["message_thread_id"], 42);
}

#[test]
fn discord_decoration_is_a_toggle() {
    let mut cfg = NotificationChannelConfig {
        webhook_url: some("https://discord.test/api/webhooks/1/x"),
        ..Default::default()
    };
    let (url, body) = json_body("discord", &cfg);
    assert_eq!(url, "https://discord.test/api/webhooks/1/x");
    assert_eq!(body["embeds"][0]["title"], "🔔 Deployed web");
    assert_eq!(body["embeds"][0]["description"], "All good <b>");

    cfg.decoration = Some(false);
    assert_eq!(json_body("discord", &cfg).1["embeds"][0]["title"], "Deployed web");
}

#[test]
fn lark_sends_an_interactive_card() {
    let cfg = NotificationChannelConfig {
        webhook_url: some("https://open.lark.test/hook/1"),
        ..Default::default()
    };
    let (_, body) = json_body("lark", &cfg);

    assert_eq!(body["msg_type"], "interactive");
    assert_eq!(body["card"]["header"]["title"]["content"], "Deployed web");
    assert_eq!(body["card"]["elements"][0]["content"], "All good <b>");
}

#[test]
fn gotify_authenticates_with_the_app_token_and_defaults_to_priority_five() {
    let mut cfg = NotificationChannelConfig {
        server_url: some("https://gotify.test/"),
        app_token: some("tok"),
        decoration: Some(false),
        ..Default::default()
    };
    let request = build_request("gotify", &cfg, &alert("Deployed web", "ok")).unwrap();
    assert_eq!(request.url, "https://gotify.test/message");
    assert_eq!(request.headers, vec![("X-Gotify-Key".to_string(), "tok".to_string())]);
    let RequestBody::Json(body) = request.body else {
        panic!()
    };
    assert_eq!(body["title"], "Deployed web");
    assert_eq!(body["priority"], 5);

    cfg.priority = Some(8);
    assert_eq!(json_body("gotify", &cfg).1["priority"], 8);
}

#[test]
fn ntfy_publishes_to_the_topic_with_an_optional_bearer_token() {
    let mut cfg = NotificationChannelConfig {
        server_url: some("https://ntfy.test"),
        topic: some("ops"),
        ..Default::default()
    };
    let request = build_request("ntfy", &cfg, &alert("Deployed web", "ok")).unwrap();
    assert!(request.headers.is_empty());
    let RequestBody::Json(body) = request.body else {
        panic!()
    };
    assert_eq!(body["topic"], "ops");
    assert_eq!(body["priority"], 3);

    cfg.access_token = some("tk_1");
    cfg.priority = Some(5);
    let request = build_request("ntfy", &cfg, &alert("Deployed web", "ok")).unwrap();
    assert_eq!(
        request.headers,
        vec![("Authorization".to_string(), "Bearer tk_1".to_string())]
    );
}

#[test]
fn mattermost_prefixes_the_channel_with_a_hash() {
    let mut cfg = NotificationChannelConfig {
        webhook_url: some("https://mm.test/hooks/abc"),
        channel: some("town-square"),
        ..Default::default()
    };
    let (_, body) = json_body("mattermost", &cfg);
    assert_eq!(body["channel"], "#town-square");
    assert_eq!(body["text"], "**Deployed web**\n\nAll good <b>");

    cfg.channel = None;
    assert!(json_body("mattermost", &cfg).1.get("channel").is_none());
}

#[test]
fn pushover_posts_a_form_and_adds_retry_for_emergencies() {
    let mut cfg = NotificationChannelConfig {
        api_token: some("app"),
        user_key: some("usr"),
        ..Default::default()
    };
    let request = build_request("pushover", &cfg, &alert("Deployed web", "ok")).unwrap();
    assert_eq!(request.url, "https://api.pushover.net/1/messages.json");
    let RequestBody::Form(fields) = request.body else {
        panic!()
    };
    assert!(fields.contains(&("token".into(), "app".into())));
    assert!(fields.contains(&("user".into(), "usr".into())));
    assert!(fields.contains(&("priority".into(), "0".into())));
    assert!(!fields.iter().any(|(name, _)| name == "retry"));

    cfg.priority = Some(2);
    let RequestBody::Form(fields) = build_request("pushover", &cfg, &alert("x", "y")).unwrap().body else {
        panic!()
    };
    assert!(fields.contains(&("retry".into(), "30".into())));
    assert!(fields.contains(&("expire".into(), "3600".into())));
}

#[test]
fn custom_webhooks_send_the_event_and_their_headers() {
    let cfg = NotificationChannelConfig {
        webhook_url: some("https://hooks.test/in"),
        headers: Some(vec![
            CustomHeader {
                key: "X-Token".into(),
                value: some("s3cret"),
                clear: false,
            },
            CustomHeader {
                key: "X-Env".into(),
                value: some("prod"),
                clear: false,
            },
        ]),
        ..Default::default()
    };
    let request = build_request("custom", &cfg, &alert("Deployed web", "ok")).unwrap();

    assert_eq!(request.url, "https://hooks.test/in");
    assert_eq!(request.headers.len(), 2);
    assert!(request.headers.contains(&("X-Token".to_string(), "s3cret".to_string())));
    assert_eq!(
        request.body,
        RequestBody::Json(json!({ "title": "Deployed web", "message": "ok", "event": "app_deploy" }))
    );
}

#[test]
fn resend_requires_recipients_and_sends_every_address() {
    let mut cfg = NotificationChannelConfig {
        api_key: some("re_1"),
        from_address: some("a@x.test"),
        ..Default::default()
    };
    assert!(build_request("resend", &cfg, &alert("s", "b")).is_err());

    cfg.to_addresses = some("ops@x.test, dev@x.test");
    let request = build_request("resend", &cfg, &alert("s", "b")).unwrap();
    assert_eq!(request.url, "https://api.resend.com/emails");
    let RequestBody::Json(body) = request.body else {
        panic!()
    };
    assert_eq!(body["to"], json!(["ops@x.test", "dev@x.test"]));
}

#[test]
fn validation_requires_each_providers_fields() {
    let blank = NotificationChannelConfig::default();
    let cases: [(&str, &str); 12] = [
        ("slack", "webhook_url"),
        ("telegram", "bot_token"),
        ("discord", "webhook_url"),
        ("lark", "webhook_url"),
        ("smtp", "smtp_host"),
        ("resend", "api_key"),
        ("gotify", "server_url"),
        ("ntfy", "server_url"),
        ("mattermost", "webhook_url"),
        ("pushover", "api_token"),
        ("custom", "webhook_url"),
        ("sms", "api_key"),
    ];
    for (kind, field) in cases {
        let (failed, _) = validate(kind, &blank).expect_err(kind);
        assert_eq!(failed, field, "{kind}");
    }
    assert_eq!(validate("carrier-pigeon", &blank).unwrap_err().0, "kind");
}

#[test]
fn validation_rejects_malformed_values() {
    let webhook = |url: &str| NotificationChannelConfig {
        webhook_url: some(url),
        ..Default::default()
    };
    assert!(validate("discord", &webhook("ftp://x.test/hook")).is_err());
    assert!(validate("discord", &webhook("https://x.test/hook")).is_ok());

    let ntfy = NotificationChannelConfig {
        server_url: some("https://ntfy.test"),
        topic: some("a/b"),
        ..Default::default()
    };
    assert!(validate("ntfy", &ntfy).is_err());
    let ntfy = NotificationChannelConfig {
        topic: some("ops"),
        priority: Some(6),
        ..ntfy
    };
    assert_eq!(validate("ntfy", &ntfy).unwrap_err().0, "priority");

    let gotify = NotificationChannelConfig {
        server_url: some("https://g.test"),
        app_token: some("t"),
        priority: Some(11),
        ..Default::default()
    };
    assert_eq!(validate("gotify", &gotify).unwrap_err().0, "priority");

    let pushover = NotificationChannelConfig {
        api_token: some("a"),
        user_key: some("u"),
        priority: Some(2),
        retry: Some(10),
        ..Default::default()
    };
    assert_eq!(validate("pushover", &pushover).unwrap_err().0, "retry");

    let smtp = NotificationChannelConfig {
        smtp_host: some("mail.test"),
        from_address: some("a@x.test"),
        to_addresses: some("ok@x.test, nope"),
        ..Default::default()
    };
    assert_eq!(validate("smtp", &smtp).unwrap_err().0, "to_addresses");

    let custom = NotificationChannelConfig {
        webhook_url: some("https://x.test"),
        headers: Some(vec![CustomHeader {
            key: "Bad Header".into(),
            value: some("v"),
            clear: false,
        }]),
        ..Default::default()
    };
    assert_eq!(validate("custom", &custom).unwrap_err().0, "headers");
}

#[test]
fn slack_accepts_either_a_webhook_or_a_bot_token() {
    let bot = NotificationChannelConfig {
        bot_token: some("xoxb-1"),
        channel_id: some("C1"),
        ..Default::default()
    };
    assert!(validate("slack", &bot).is_ok());
    let hook = NotificationChannelConfig {
        webhook_url: some("https://hooks.slack.test/x"),
        ..Default::default()
    };
    assert!(validate("slack", &hook).is_ok());
}

#[test]
fn channels_without_toggles_receive_everything_and_toggles_filter() {
    let legacy = NotificationChannelConfig::default();
    assert!(legacy.wants(NotificationEvent::AppBuildError));
    assert!(legacy.wants(NotificationEvent::Certificate));

    let only_backups = NotificationChannelConfig {
        events: Some(NotificationEvents {
            app_deploy: false,
            app_build_error: false,
            database_backup: true,
            volume_backup: false,
            server_status: false,
            schedule_failure: false,
            certificate: false,
        }),
        ..Default::default()
    };
    assert!(only_backups.wants(NotificationEvent::DatabaseBackup));
    assert!(!only_backups.wants(NotificationEvent::AppDeploy));
    assert!(!only_backups.wants(NotificationEvent::ScheduleFailure));
}

#[test]
fn stored_configs_without_events_or_new_fields_still_load() {
    let cfg: NotificationChannelConfig =
        serde_json::from_str(r#"{"bot_token":"xoxb-1","channel_id":"C1"}"#).expect("a legacy config");
    assert!(cfg.events.is_none());
    assert!(cfg.wants(NotificationEvent::AppDeploy));

    let partial: NotificationChannelConfig = serde_json::from_str(r#"{"events":{"app_deploy":false}}"#).unwrap();
    assert!(!partial.wants(NotificationEvent::AppDeploy));
    assert!(partial.wants(NotificationEvent::AppBuildError));
}

async fn discord_channel(user: &User, name: &str, url: &str, events: Option<Value>) -> laravel::Result<()> {
    let mut config = json!({ "webhook_url": url });
    if let Some(events) = events {
        config["events"] = events;
    }
    let config: NotificationChannelConfig = serde_json::from_value(config).unwrap();
    create!(NotificationChannel {
        user_id: user.id,
        name: name,
        kind: "discord",
        summary: "Discord",
        config_encrypted: &config,
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn dispatch_alert_only_reaches_channels_subscribed_to_the_event(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    discord_channel(&user, "everything", "https://discord.test/everything", None).await?;
    discord_channel(
        &user,
        "backups-only",
        "https://discord.test/backups",
        Some(json!({ "app_deploy": false, "database_backup": true })),
    )
    .await?;
    let other = User::factory().create().await?;
    discord_channel(&other, "someone-else", "https://discord.test/other", None).await?;
    let http = client::fake();

    dispatch_alert(user.id, NotificationEvent::AppDeploy, "Deployed", "web").await;

    http.assert_sent_count(1);
    http.assert_sent(|request| request.url().contains("discord.test/everything"));

    dispatch_alert(user.id, NotificationEvent::DatabaseBackup, "Backup", "db").await;
    http.assert_sent_count(3);
    http.assert_sent(|request| request.url().contains("discord.test/backups"));

    Ok(())
}

#[laravel::test]
async fn send_alert_and_probes_deliver_over_http(_app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let cfg = NotificationChannelConfig {
        server_url: some("https://gotify.test"),
        app_token: some("tok"),
        ..Default::default()
    };

    send_alert("gotify", &cfg, "Hello", "World").await.expect("sent");
    http.assert_sent(|r| r.url() == "https://gotify.test/message" && r.has_header("X-Gotify-Key", "tok"));

    let message = probe_channel("gotify", &cfg).await.expect("the test is sent");
    assert_eq!(message, "Test message sent via Gotify.");

    let broken = client::fake().with("gotify.test/*", 401);
    let error = send_alert("gotify", &cfg, "Hello", "World").await.unwrap_err();
    assert!(error.contains("401"), "{error}");
    drop(broken);

    let invalid = probe_channel("gotify", &NotificationChannelConfig::default())
        .await
        .unwrap_err();
    assert_eq!(invalid, "Server URL is required.");

    Ok(())
}

#[laravel::test]
async fn lark_rejections_are_reported(_app: Application) -> laravel::Result<()> {
    let _http = client::fake().with(
        "open.lark.test/*",
        json!({ "code": 19001, "msg": "param invalid: incoming webhook access token invalid" }),
    );
    let cfg = NotificationChannelConfig {
        webhook_url: some("https://open.lark.test/hook/1"),
        ..Default::default()
    };

    let error = send_alert("lark", &cfg, "s", "b").await.unwrap_err();
    assert!(error.contains("19001"), "{error}");

    Ok(())
}

#[laravel::test]
async fn secrets_are_redacted_for_the_browser_and_kept_when_left_blank(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/notification-channels")
        .acting_as(&user)
        .json(json!({
            "name": "hooks",
            "kind": "custom",
            "config": {
                "webhook_url": "https://hooks.test/secret-path",
                "headers": [{ "key": "Authorization", "value": "Bearer abc" }],
                "events": { "app_deploy": false },
            },
        }))
        .await
        .assert_redirect_to("/notification-channels");

    app.get("/notification-channels")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("channels.0.config.webhook_url", Value::Null)
        .equals("channels.0.config.headers.0.key", "Authorization")
        .equals("channels.0.config.headers.0.value", Value::Null)
        .equals("channels.0.config.events.app_deploy", false)
        .equals("channels.0.config.events.app_build_error", true)
        .equals("channels.0.secrets_set", json!(["webhook_url", "headers"]))
        .equals("channels.0.summary", "Custom webhook · hooks.test");

    let channel = NotificationChannel::query().first().await?.expect("a channel");
    app.patch(format!("/notification-channels/{}", channel.id))
        .acting_as(&user)
        .json(json!({
            "name": "hooks",
            "kind": "custom",
            "config": {
                "headers": [{ "key": "authorization" }, { "key": "X-New", "value": "n" }],
                "events": { "app_deploy": true },
            },
        }))
        .await
        .assert_redirect_to("/notification-channels");

    let saved = NotificationChannel::find(channel.id).await?.expect("still there");
    let config = &*saved.config_encrypted;
    assert_eq!(config.webhook_url.as_deref(), Some("https://hooks.test/secret-path"));
    let headers = config.headers.as_ref().expect("headers");
    assert_eq!(headers[0].value.as_deref(), Some("Bearer abc"));
    assert_eq!(headers[1].value.as_deref(), Some("n"));
    assert!(config.wants(NotificationEvent::AppDeploy));

    Ok(())
}

#[laravel::test]
async fn invalid_configs_are_rejected_with_field_errors(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (kind, config, message) in [
        ("discord", json!({}), "Webhook URL is required."),
        ("telegram", json!({ "bot_token": "1:a" }), "Chat ID is required."),
        (
            "ntfy",
            json!({ "server_url": "https://n.test", "topic": "t", "priority": 9 }),
            "Priority must be between 1 and 5.",
        ),
        ("pushover", json!({ "api_token": "a" }), "User Key is required."),
        ("bogus", json!({}), "Unsupported notification channel: bogus"),
    ] {
        app.post("/notification-channels")
            .acting_as(&user)
            .json(json!({ "name": format!("bad-{kind}"), "kind": kind, "config": config }))
            .await
            .assert_status(422)
            .assert_json_path("message", message);
    }
    assert_eq!(NotificationChannel::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn testing_an_edit_uses_the_saved_secrets(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/notification-channels")
        .acting_as(&user)
        .json(json!({
            "name": "push",
            "kind": "gotify",
            "config": { "server_url": "https://gotify.test", "app_token": "saved-token" },
        }))
        .await
        .assert_redirect_to("/notification-channels");
    let channel = NotificationChannel::query().first().await?.expect("a channel");
    let http = client::fake();

    app.post("/notification-channels/test")
        .acting_as(&user)
        .json(json!({
            "kind": "gotify",
            "channel_id": channel.id,
            "config": { "server_url": "https://gotify.test" },
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    http.assert_sent(|r| r.has_header("X-Gotify-Key", "saved-token"));

    Ok(())
}

#[laravel::test]
async fn finished_deployments_alert_by_outcome(_app: Application) -> laravel::Result<()> {
    use app::events::DeploymentFinished;

    let user = User::factory().create().await?;
    discord_channel(
        &user,
        "deploys",
        "https://discord.test/deploys",
        Some(json!({ "app_deploy": true, "app_build_error": false })),
    )
    .await?;
    discord_channel(
        &user,
        "errors",
        "https://discord.test/errors",
        Some(json!({ "app_deploy": false, "app_build_error": true })),
    )
    .await?;
    let http = client::fake();
    let finished = |status: &str| DeploymentFinished {
        user_id: user.id,
        service_id: 1,
        service_name: "web".into(),
        deployment_id: 7,
        status: status.into(),
        summary: "done".into(),
    };

    finished("succeeded").dispatch().await?;
    http.assert_sent_count(1);
    http.assert_sent(|r| r.url().ends_with("/deploys"));

    finished("failed").dispatch().await?;
    http.assert_sent_count(2);
    http.assert_sent(|r| r.url().ends_with("/errors"));

    Ok(())
}

#[test]
fn slack_bots_need_a_channel_to_post_in() {
    let bot = NotificationChannelConfig {
        bot_token: some("xoxb-1"),
        ..Default::default()
    };
    assert_eq!(validate("slack", &bot).unwrap_err().0, "channel_id");
}

#[test]
fn sms_needs_a_sender_and_an_international_recipient() {
    let sms = |from: Option<&str>, to: Option<&str>| NotificationChannelConfig {
        api_key: some("KEY"),
        from_number: from.map(str::to_string),
        to_number: to.map(str::to_string),
        ..Default::default()
    };

    assert_eq!(
        validate("sms", &sms(None, Some("+15555550123"))).unwrap_err().0,
        "from_number"
    );
    assert_eq!(
        validate("sms", &sms(Some("+15555550100"), None)).unwrap_err().0,
        "to_number"
    );
    for bad in ["5555550123", "+1 555 555", "+0123456789", "+123", "ops"] {
        let failed = validate("sms", &sms(Some("+15555550100"), Some(bad))).unwrap_err();
        assert_eq!(failed.0, "to_number", "{bad}");
    }
    assert!(validate("sms", &sms(Some("+15555550100"), Some("+442071838750"))).is_ok());
    assert!(validate("sms", &sms(Some("72345"), Some("+442071838750"))).is_ok());
}

#[test]
fn email_channels_need_a_recipient() {
    let smtp = NotificationChannelConfig {
        smtp_host: some("mail.test"),
        from_address: some("a@x.test"),
        ..Default::default()
    };
    assert_eq!(validate("smtp", &smtp).unwrap_err().0, "to_addresses");
}

#[test]
fn resend_sends_under_the_from_name() {
    let cfg = NotificationChannelConfig {
        api_key: some("re_1"),
        from_address: some("alerts@x.test"),
        from_name: some("Ops, Panel"),
        to_addresses: some("ops@x.test"),
        ..Default::default()
    };
    let (_, body) = json_body("resend", &cfg);

    assert_eq!(body["from"], "\"Ops, Panel\" <alerts@x.test>");
}

#[laravel::test]
async fn sms_tests_send_the_message_alerts_would(_app: Application) -> laravel::Result<()> {
    let http = client::fake();
    let cfg = NotificationChannelConfig {
        api_key: some("KEY"),
        from_number: some("+15555550100"),
        to_number: some("+15555550123"),
        ..Default::default()
    };

    probe_channel("sms", &cfg).await.expect("sent");

    http.assert_sent(|r| r.url() == "https://api.telnyx.com/v2/messages");
    Ok(())
}

#[laravel::test]
async fn the_default_channel_catches_alerts_no_channel_subscribes_to(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let muted = Some(json!({ "certificate": false }));
    discord_channel(&user, "other", "https://discord.test/other", muted.clone()).await?;
    discord_channel(&user, "fallback", "https://discord.test/fallback", muted).await?;
    let mut fallback = NotificationChannel::query()
        .filter(NotificationChannel::name.eq("fallback"))
        .first()
        .await?
        .expect("the channel");
    update!(fallback { is_default: true }).await?;
    let http = client::fake();

    dispatch_alert(user.id, NotificationEvent::Certificate, "Expiring", "web").await;

    http.assert_sent_count(1);
    http.assert_sent(|r| r.url().ends_with("/fallback"));
    Ok(())
}

#[laravel::test]
async fn only_one_channel_stays_the_default(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    for name in ["first", "second"] {
        app.post("/notification-channels")
            .acting_as(&user)
            .json(json!({
                "name": name,
                "kind": "discord",
                "is_default": true,
                "config": { "webhook_url": "https://discord.test/hook" },
            }))
            .await
            .assert_redirect_to("/notification-channels");
    }

    let defaults = NotificationChannel::query()
        .filter(NotificationChannel::is_default.eq(true))
        .get()
        .await?;
    assert_eq!(defaults.len(), 1);
    assert_eq!(defaults[0].name, "second");
    Ok(())
}
