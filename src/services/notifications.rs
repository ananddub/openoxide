use laravel::notification::{self, ReceivesSlack};
use laravel::slack::{self, Message, Route, Section};
use serde::Serialize;

use crate::models::NotificationChannel;
use crate::services::{mail, notification_providers};

/// The alert kinds a channel can be subscribed to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotificationEvent {
    AppDeploy,
    AppBuildError,
    DatabaseBackup,
    VolumeBackup,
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
            Self::ServerStatus => "server_status",
            Self::ScheduleFailure => "schedule_failure",
            Self::Certificate => "certificate",
        }
    }
}

const DELIVERY_LIMIT: std::time::Duration = std::time::Duration::from_secs(25);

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
    /// Sent by the edit form to drop the saved value instead of keeping it.
    #[serde(default, skip_serializing)]
    pub clear: bool,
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
    /// Secrets the edit form asks to drop, since a blank one otherwise means "keep". Never stored.
    #[serde(default, skip_serializing)]
    pub clear_secrets: Option<Vec<String>>,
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
                        clear: false,
                    })
                    .collect()
            }),
            ..self.clone()
        }
    }

    /// Fills secrets left blank on an edit from `existing`; a blank secret means "keep" unless
    /// it is being cleared. Supplying one side of Slack's webhook-or-bot choice drops the other.
    pub fn keeping_secrets_of(self, existing: &Self) -> Self {
        let filled = |field: &Option<String>| field.as_deref().is_some_and(|v| !v.trim().is_empty());
        let cleared = self.clear_secrets.clone().unwrap_or_default();
        let webhook = filled(&self.webhook_url);
        let slack_bot = !webhook && filled(&self.channel_id);
        let keep = |name: &str, sent: Option<String>, saved: &Option<String>| {
            sent.or_else(|| saved.clone().filter(|_| !cleared.iter().any(|c| c == name)))
        };
        let headers = self.headers.map(|headers| {
            headers
                .into_iter()
                .map(|h| {
                    let kept = existing
                        .headers
                        .iter()
                        .flatten()
                        .find(|old| !h.clear && old.key.eq_ignore_ascii_case(&h.key))
                        .and_then(|old| old.value.clone());
                    CustomHeader {
                        value: h.value.or(kept),
                        ..h
                    }
                })
                .collect()
        });
        Self {
            api_key: keep("api_key", self.api_key, &existing.api_key),
            password: keep("password", self.password, &existing.password),
            bot_token: match self.bot_token {
                None if webhook => None,
                sent => keep("bot_token", sent, &existing.bot_token),
            },
            webhook_url: match self.webhook_url {
                None if slack_bot => None,
                sent => keep("webhook_url", sent, &existing.webhook_url),
            },
            app_token: keep("app_token", self.app_token, &existing.app_token),
            access_token: keep("access_token", self.access_token, &existing.access_token),
            api_token: keep("api_token", self.api_token, &existing.api_token),
            user_key: keep("user_key", self.user_key, &existing.user_key),
            headers,
            clear_secrets: None,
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

fn uses_slack_bot(cfg: &NotificationChannelConfig) -> bool {
    cfg.webhook_url.as_deref().is_none_or(|url| url.trim().is_empty())
}

pub async fn probe_channel(kind: &str, cfg: &NotificationChannelConfig) -> Result<String, String> {
    notification_providers::validate(kind, cfg).map_err(|(_, message)| message)?;
    let label = notification_providers::provider_label(kind);
    match kind {
        "resend" => {
            let from = cfg.from_address.as_deref().unwrap_or("");
            let from = mail::sender(from, cfg.from_name.as_deref())?.to_string();
            mail::probe_resend(cfg.api_key.as_deref().unwrap_or(""), &from, cfg.to_addresses.as_deref()).await
        }
        "smtp" => mail::probe_smtp(cfg).await,
        // The same path alerts take, so a passing test means alerts arrive...
        _ => {
            let alert = Alert {
                event: None,
                subject: "OpenOxide — test notification",
                body: "This channel is connected and will receive OpenOxide alerts.",
            };
            deliver(kind, cfg, &alert).await?;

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

const ALERT_EXCERPT_CHARS: usize = 400;

/// External alerts carry the tail of a failed build's output, where the error is, and a link to the
/// full logs rather than kilobytes of raw Docker or pip output.
pub fn deployment_alert_body(summary: &str, deployment_id: u64) -> String {
    let lines: Vec<&str> = summary
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let mut excerpt = String::new();
    for line in lines.iter().rev() {
        let needed = line.chars().count() + usize::from(!excerpt.is_empty());
        if excerpt.chars().count() + needed > ALERT_EXCERPT_CHARS {
            if excerpt.is_empty() {
                let tail: Vec<char> = line.chars().rev().take(ALERT_EXCERPT_CHARS).collect();
                excerpt = tail.into_iter().rev().collect();
            }
            break;
        }
        excerpt = if excerpt.is_empty() {
            line.to_string()
        } else {
            format!("{line}\n{excerpt}")
        };
    }
    let truncated = excerpt.chars().count() < summary.trim().chars().count();
    let link = format!(
        "{}/deployments/{deployment_id}",
        laravel::config().app.url.trim_end_matches('/')
    );

    let mut body = String::new();
    if truncated {
        body.push_str("…\n");
    }
    body.push_str(&excerpt);
    if !body.is_empty() {
        body.push_str("\n\n");
    }
    body.push_str(&format!("Full logs: {link}"));
    body
}

/// Sends `event` to each of the user's channels that has it enabled, or to the default
/// channel when none has, so no alert goes unheard.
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
    let mut targets: Vec<_> = channels.iter().filter(|c| c.config_encrypted.wants(event)).collect();
    if targets.is_empty() {
        targets = channels.iter().filter(|c| c.is_default).collect();
    }
    // Together, so a channel that hangs delays the job that raised the alert by one limit, not one per channel.
    futures_util::future::join_all(targets.into_iter().map(|channel| async {
        let delivered = tokio::time::timeout(
            DELIVERY_LIMIT,
            deliver(&channel.kind, &channel.config_encrypted, &alert),
        )
        .await
        .unwrap_or_else(|_| Err("the channel did not answer in time".to_string()));
        if let Err(err) = delivered {
            tracing::warn!(channel = %channel.name, error = %err, "Alert delivery failed");
        }
    }))
    .await;
}
