use std::time::Duration;

use laravel::http::client;
use laravel::notification::{self, ReceivesSlack};
use laravel::slack::{self, Message, Route, Section};
use serde::Serialize;
use serde_json::json;

use crate::models::NotificationChannel;
use crate::services::{mail, notification_providers};

/// The alert kinds a channel can be subscribed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationEvent {
    AppDeploy,
    AppBuildError,
    DatabaseBackup,
    VolumeBackup,
    DockerCleanup,
    ServerThreshold,
    ServerStatus,
    ScheduleFailure,
    Certificate,
}

impl NotificationEvent {
    pub fn key(self) -> &'static str {
        match self {
            Self::AppDeploy => "app_deploy",
            Self::AppBuildError => "app_build_error",
            Self::DatabaseBackup => "database_backup",
            Self::VolumeBackup => "volume_backup",
            Self::DockerCleanup => "docker_cleanup",
            Self::ServerThreshold => "server_threshold",
            Self::ServerStatus => "server_status",
            Self::ScheduleFailure => "schedule_failure",
            Self::Certificate => "certificate",
        }
    }
}

fn enabled() -> bool {
    true
}

/// Per-channel event toggles. Channels saved before toggles existed carry none and receive every event.
#[laravel::input]
#[derive(Clone, Debug, Serialize)]
pub struct NotificationEvents {
    #[serde(default = "enabled")]
    pub app_deploy: bool,
    #[serde(default = "enabled")]
    pub app_build_error: bool,
    #[serde(default = "enabled")]
    pub database_backup: bool,
    #[serde(default = "enabled")]
    pub volume_backup: bool,
    #[serde(default = "enabled")]
    pub docker_cleanup: bool,
    #[serde(default = "enabled")]
    pub server_threshold: bool,
    #[serde(default = "enabled")]
    pub server_status: bool,
    #[serde(default = "enabled")]
    pub schedule_failure: bool,
    #[serde(default = "enabled")]
    pub certificate: bool,
}

impl Default for NotificationEvents {
    fn default() -> Self {
        Self {
            app_deploy: true,
            app_build_error: true,
            database_backup: true,
            volume_backup: true,
            docker_cleanup: true,
            server_threshold: true,
            server_status: true,
            schedule_failure: true,
            certificate: true,
        }
    }
}

impl NotificationEvents {
    pub fn allows(&self, event: NotificationEvent) -> bool {
        match event {
            NotificationEvent::AppDeploy => self.app_deploy,
            NotificationEvent::AppBuildError => self.app_build_error,
            NotificationEvent::DatabaseBackup => self.database_backup,
            NotificationEvent::VolumeBackup => self.volume_backup,
            NotificationEvent::DockerCleanup => self.docker_cleanup,
            NotificationEvent::ServerThreshold => self.server_threshold,
            NotificationEvent::ServerStatus => self.server_status,
            NotificationEvent::ScheduleFailure => self.schedule_failure,
            NotificationEvent::Certificate => self.certificate,
        }
    }
}

#[laravel::input]
#[derive(Clone, Debug, Default, Serialize, laravel::db::Json)]
pub struct CustomHeader {
    pub key: String,
    pub value: Option<String>,
}

/// A message on its way to a channel.
pub struct Alert<'a> {
    pub event: Option<NotificationEvent>,
    pub subject: &'a str,
    pub body: &'a str,
}

#[laravel::input]
#[derive(Clone, Debug, Default, Serialize, laravel::db::Json)]
pub struct NotificationChannelConfig {
    // Resend / SMTP
    pub api_key: Option<String>,
    pub from_address: Option<String>,
    pub from_name: Option<String>,
    pub to_addresses: Option<String>,
    pub smtp_host: Option<String>,
    pub smtp_port: Option<i32>,
    pub encryption: Option<String>,
    pub username: Option<String>,
    pub password: Option<String>,
    // Slack: a bot token + channel_id (laravel::slack) or an incoming webhook (+ optional channel)
    pub bot_token: Option<String>,
    pub channel_id: Option<String>,
    // SMS / Telnyx (laravel::sms)
    pub from_number: Option<String>,
    pub to_number: Option<String>,
    // Slack / Discord / Lark / Mattermost / Custom
    pub webhook_url: Option<String>,
    // Slack webhook / Mattermost
    pub channel: Option<String>,
    // Telegram (bot_token above)
    pub chat_id: Option<String>,
    pub message_thread_id: Option<String>,
    // Discord / Gotify
    pub decoration: Option<bool>,
    // Gotify / ntfy
    pub server_url: Option<String>,
    pub app_token: Option<String>,
    pub topic: Option<String>,
    pub access_token: Option<String>,
    // Gotify / ntfy / Pushover
    pub priority: Option<i32>,
    // Pushover
    pub api_token: Option<String>,
    pub user_key: Option<String>,
    pub retry: Option<i32>,
    pub expire: Option<i32>,
    // Custom
    pub headers: Option<Vec<CustomHeader>>,
    pub events: Option<NotificationEvents>,
}

impl NotificationChannelConfig {
    pub fn wants(&self, event: NotificationEvent) -> bool {
        self.events.as_ref().is_none_or(|events| events.allows(event))
    }

    /// The names of the secrets this config holds, so the edit form can say "set" without seeing them.
    pub fn secrets_set(&self) -> Vec<&'static str> {
        let filled = |field: &Option<String>| field.as_deref().is_some_and(|v| !v.trim().is_empty());
        let mut set: Vec<&'static str> = [
            ("api_key", &self.api_key),
            ("password", &self.password),
            ("bot_token", &self.bot_token),
            ("webhook_url", &self.webhook_url),
            ("app_token", &self.app_token),
            ("access_token", &self.access_token),
            ("api_token", &self.api_token),
            ("user_key", &self.user_key),
        ]
        .into_iter()
        .filter_map(|(name, field)| filled(field).then_some(name))
        .collect();
        if self.headers.iter().flatten().any(|h| filled(&h.value)) {
            set.push("headers");
        }

        set
    }

    /// This config with every secret removed. Header names stay so they can be edited.
    pub fn redacted(&self) -> Self {
        Self {
            api_key: None,
            password: None,
            bot_token: None,
            webhook_url: None,
            app_token: None,
            access_token: None,
            api_token: None,
            user_key: None,
            headers: self.headers.as_ref().map(|headers| {
                headers
                    .iter()
                    .map(|h| CustomHeader {
                        key: h.key.clone(),
                        value: None,
                    })
                    .collect()
            }),
            ..self.clone()
        }
    }

    /// Fills secrets left blank on an edit from `existing`; a blank secret means "keep".
    pub fn keeping_secrets_of(self, existing: &Self) -> Self {
        let headers = self.headers.map(|headers| {
            headers
                .into_iter()
                .map(|h| {
                    let kept = existing
                        .headers
                        .iter()
                        .flatten()
                        .find(|old| old.key.eq_ignore_ascii_case(&h.key))
                        .and_then(|old| old.value.clone());
                    CustomHeader {
                        value: h.value.or(kept),
                        ..h
                    }
                })
                .collect()
        });
        Self {
            api_key: self.api_key.or_else(|| existing.api_key.clone()),
            password: self.password.or_else(|| existing.password.clone()),
            bot_token: self.bot_token.or_else(|| existing.bot_token.clone()),
            webhook_url: self.webhook_url.or_else(|| existing.webhook_url.clone()),
            app_token: self.app_token.or_else(|| existing.app_token.clone()),
            access_token: self.access_token.or_else(|| existing.access_token.clone()),
            api_token: self.api_token.or_else(|| existing.api_token.clone()),
            user_key: self.user_key.or_else(|| existing.user_key.clone()),
            headers,
            ..self
        }
    }
}

pub fn build_summary(kind: &str, cfg: &NotificationChannelConfig) -> String {
    let text = |field: &Option<String>| {
        field
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let host = |field: &Option<String>| text(field).map(|url| notification_providers::host_of(&url));
    let label = notification_providers::provider_label(kind);
    let detail = match kind {
        "resend" => text(&cfg.from_address),
        "smtp" => {
            return format!(
                "{}:{}",
                cfg.smtp_host.as_deref().unwrap_or("smtp"),
                cfg.smtp_port.unwrap_or(587)
            );
        }
        "slack" => text(&cfg.channel).or_else(|| text(&cfg.channel_id)),
        "telegram" => text(&cfg.chat_id),
        "gotify" => host(&cfg.server_url),
        "ntfy" => host(&cfg.server_url)
            .zip(text(&cfg.topic))
            .map(|(host, topic)| format!("{host}/{topic}")),
        "mattermost" => text(&cfg.channel).map(|c| format!("#{}", c.trim_start_matches('#'))),
        "discord" | "lark" | "custom" => host(&cfg.webhook_url),
        "sms" => text(&cfg.to_number).or_else(|| text(&cfg.from_number)),
        _ => return kind.to_string(),
    };

    detail.map_or_else(|| label.to_string(), |detail| format!("{label} · {detail}"))
}

struct SlackTarget {
    channel: String,
    token: String,
}

impl ReceivesSlack for SlackTarget {
    fn slack_route(&self) -> Option<Route> {
        Some(Route::channel(&self.channel).token(&self.token))
    }
}

struct SlackAlert {
    title: String,
    body: String,
}

#[laravel::notification]
impl SlackAlert {
    fn slack(&self, _target: &SlackTarget) -> Message {
        if self.body.is_empty() {
            Message::new(&self.title)
        } else {
            Message::new(format!("{}: {}", self.title, self.body))
                .section(Section::new(slack::markdown!("*{}*\n{}", self.title, self.body)))
        }
    }
}

pub async fn probe_slack(bot_token: &str, channel_id: Option<&str>) -> Result<String, String> {
    let token = bot_token.trim();
    if token.is_empty() {
        return Err("Slack Bot Token (xoxb-...) is required.".to_string());
    }

    if let Some(ch) = channel_id.map(str::trim).filter(|s| !s.is_empty()) {
        let target = SlackTarget {
            channel: ch.to_string(),
            token: token.to_string(),
        };
        notification::to(&target)
            .send(SlackAlert {
                title: "OpenOxide — Slack notification channel connected.".to_string(),
                body: String::new(),
            })
            .await
            .map_err(|e| format!("Slack API error: {e}"))?;

        return Ok(format!("Test message posted to Slack channel {ch}."));
    }

    let res = client::post("https://slack.com/api/auth.test")
        .timeout(Duration::from_secs(10))
        .header("Authorization", format!("Bearer {token}"))
        .await
        .map_err(|e| format!("Slack API request failed: {e}"))?;

    let val: serde_json::Value = serde_json::from_str(&res.text()).unwrap_or_else(|_| json!({}));
    if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        let team = val.get("team").and_then(|v| v.as_str()).unwrap_or("workspace");
        Ok(format!("Slack Bot verified for {team}."))
    } else {
        let err = val.get("error").and_then(|v| v.as_str()).unwrap_or("invalid_auth");
        Err(format!("Slack API error: {err}"))
    }
}

pub async fn probe_telnyx(api_key: &str) -> Result<String, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("Telnyx API key is required.".to_string());
    }

    let res = client::get("https://api.telnyx.com/v2/messaging_profiles")
        .timeout(Duration::from_secs(10))
        .header("Authorization", format!("Bearer {key}"))
        .await
        .map_err(|e| format!("Telnyx API request failed: {e}"))?;

    let status = res.status().as_u16();
    if status == 200 {
        Ok("Telnyx SMS API key verified (HTTP 200).".to_string())
    } else {
        let body = res.text();
        Err(format!("Telnyx returned HTTP {status}: {body}"))
    }
}

fn uses_slack_bot(cfg: &NotificationChannelConfig) -> bool {
    cfg.webhook_url.as_deref().is_none_or(|url| url.trim().is_empty())
}

pub async fn probe_channel(kind: &str, cfg: &NotificationChannelConfig) -> Result<String, String> {
    notification_providers::validate(kind, cfg).map_err(|(_, message)| message)?;
    let label = notification_providers::provider_label(kind);
    match kind {
        "resend" => {
            mail::probe_resend(
                cfg.api_key.as_deref().unwrap_or(""),
                cfg.from_address.as_deref().unwrap_or(""),
                cfg.to_addresses.as_deref(),
            )
            .await
        }
        "smtp" => {
            mail::probe_smtp(
                cfg.smtp_host.as_deref().unwrap_or(""),
                cfg.smtp_port.unwrap_or(587),
                cfg.username.as_deref().unwrap_or(""),
                cfg.password.as_deref().unwrap_or(""),
            )
            .await
        }
        "slack" if uses_slack_bot(cfg) => {
            probe_slack(cfg.bot_token.as_deref().unwrap_or(""), cfg.channel_id.as_deref()).await
        }
        "sms" => probe_telnyx(cfg.api_key.as_deref().unwrap_or("")).await,
        _ => {
            let alert = Alert {
                event: None,
                subject: "OpenOxide — test notification",
                body: "This channel is connected and will receive OpenOxide alerts.",
            };
            notification_providers::build_request(kind, cfg, &alert)?
                .send(label)
                .await?;

            Ok(format!("Test message sent via {label}."))
        }
    }
}

async fn deliver(kind: &str, cfg: &NotificationChannelConfig, alert: &Alert<'_>) -> Result<(), String> {
    let (subject, body) = (alert.subject, alert.body);
    match kind {
        "smtp" => mail::send_smtp(cfg, subject, body).await,
        "slack" if uses_slack_bot(cfg) => {
            let token = cfg.bot_token.as_deref().unwrap_or("").trim();
            let ch = cfg.channel_id.as_deref().unwrap_or("").trim();
            if token.is_empty() || ch.is_empty() {
                return Err("Slack alert requires a webhook_url, or a bot_token and channel_id.".to_string());
            }
            let target = SlackTarget {
                channel: ch.to_string(),
                token: token.to_string(),
            };
            notification::to(&target)
                .send(SlackAlert {
                    title: subject.to_string(),
                    body: body.to_string(),
                })
                .await
                .map_err(|e| format!("Slack send failed: {e}"))?;
            Ok(())
        }
        _ => {
            let label = notification_providers::provider_label(kind);
            notification_providers::build_request(kind, cfg, alert)?
                .send(label)
                .await
        }
    }
}

/// Sends to one channel regardless of its event toggles.
pub async fn send_alert(kind: &str, cfg: &NotificationChannelConfig, subject: &str, body: &str) -> Result<(), String> {
    deliver(
        kind,
        cfg,
        &Alert {
            event: None,
            subject,
            body,
        },
    )
    .await
}

/// Sends `event` to each of the user's channels that has it enabled.
pub async fn dispatch_alert(user_id: u64, event: NotificationEvent, subject: &str, body: &str) {
    let Ok(channels) = NotificationChannel::query()
        .filter(NotificationChannel::user_id.eq(user_id))
        .get()
        .await
    else {
        return;
    };

    let alert = Alert {
        event: Some(event),
        subject,
        body,
    };
    for channel in channels.iter().filter(|c| c.config_encrypted.wants(event)) {
        if let Err(err) = deliver(&channel.kind, &channel.config_encrypted, &alert).await {
            tracing::warn!(channel = %channel.name, error = %err, "Alert delivery failed");
        }
    }
}
