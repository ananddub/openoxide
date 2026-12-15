//! Request payloads and validation for the HTTP-based notification providers.

use std::time::Duration;

use laravel::http::client;
use serde_json::{Value, json};

use crate::services::mail;
use crate::services::notifications::{Alert, NotificationChannelConfig};

pub const KINDS: [&str; 12] = [
    "slack",
    "telegram",
    "discord",
    "lark",
    "smtp",
    "resend",
    "gotify",
    "ntfy",
    "mattermost",
    "pushover",
    "custom",
    "sms",
];

#[derive(Debug, PartialEq)]
pub enum RequestBody {
    Json(Value),
    Form(Vec<(String, String)>),
}

#[derive(Debug, PartialEq)]
pub struct OutgoingRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: RequestBody,
}

impl OutgoingRequest {
    fn json(url: impl Into<String>, body: Value) -> Self {
        Self {
            url: url.into(),
            headers: Vec::new(),
            body: RequestBody::Json(body),
        }
    }

    fn header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    pub async fn send(self, provider: &str) -> Result<(), String> {
        let mut request = client::post(&self.url).timeout(Duration::from_secs(10));
        for (name, value) in self.headers {
            request = request.header(&name, value);
        }
        let response = match self.body {
            RequestBody::Json(body) => request.json(body).await,
            RequestBody::Form(fields) => request.form(fields).await,
        }
        .map_err(|e| format!("{provider} request failed: {e}"))?;

        let status = response.status();
        if !status.is_success() {
            return Err(format!(
                "{provider} returned HTTP {status}: {}",
                truncate(&response.text(), 300)
            ));
        }
        if provider == "Lark"
            && let Ok(reply) = serde_json::from_str::<Value>(&response.text())
            && let Some(code) = reply.get("code").and_then(Value::as_i64)
            && code != 0
        {
            let message = reply.get("msg").and_then(Value::as_str).unwrap_or("unknown error");
            return Err(format!("Lark rejected the message ({code}): {message}"));
        }

        Ok(())
    }
}

pub fn provider_label(kind: &str) -> &'static str {
    match kind {
        "slack" => "Slack",
        "telegram" => "Telegram",
        "discord" => "Discord",
        "lark" => "Lark",
        "smtp" => "SMTP",
        "resend" => "Resend",
        "gotify" => "Gotify",
        "ntfy" => "ntfy",
        "mattermost" => "Mattermost",
        "pushover" => "Pushover",
        "custom" => "Custom webhook",
        "sms" => "Telnyx",
        _ => "Notification",
    }
}

pub fn truncate(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let kept: String = text.chars().take(limit.saturating_sub(1)).collect();

    format!("{kept}…")
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn value(field: &Option<String>) -> &str {
    field.as_deref().unwrap_or_default().trim()
}

fn recipients(raw: &str) -> Vec<&str> {
    raw.split(',').map(str::trim).filter(|s| !s.is_empty()).collect()
}

/// The webhook host without scheme or path, safe to show because the path often holds the secret.
pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);

    rest.split(['/', '?']).next().unwrap_or_default().to_string()
}

/// Builds the HTTP call that delivers `alert` through `kind`.
pub fn build_request(
    kind: &str,
    cfg: &NotificationChannelConfig,
    alert: &Alert<'_>,
) -> Result<OutgoingRequest, String> {
    let (subject, body) = (alert.subject, alert.body);
    let decorated = cfg.decoration.unwrap_or(true);
    match kind {
        "slack" => {
            let mut payload = json!({
                "attachments": [{
                    "color": "#4A154B",
                    "pretext": format!("*{subject}*"),
                    "text": truncate(body, 3000),
                    "mrkdwn_in": ["pretext", "text"],
                }],
            });
            if let Some(channel) = cfg.channel.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                payload["channel"] = json!(channel);
            }

            Ok(OutgoingRequest::json(value(&cfg.webhook_url), payload))
        }
        "telegram" => {
            let mut payload = json!({
                "chat_id": value(&cfg.chat_id),
                "text": format!("<b>{}</b>\n{}", escape_html(subject), escape_html(&truncate(body, 3000))),
                "parse_mode": "HTML",
                "disable_web_page_preview": true,
            });
            if let Some(thread) = Some(value(&cfg.message_thread_id)).filter(|t| !t.is_empty()) {
                payload["message_thread_id"] = thread.parse::<i64>().map_or_else(|_| json!(thread), |id| json!(id));
            }

            Ok(OutgoingRequest::json(
                format!("https://api.telegram.org/bot{}/sendMessage", value(&cfg.bot_token)),
                payload,
            ))
        }
        "discord" => {
            let title = if decorated {
                format!("🔔 {subject}")
            } else {
                subject.to_string()
            };
            Ok(OutgoingRequest::json(
                value(&cfg.webhook_url),
                json!({ "embeds": [{ "title": truncate(&title, 256), "description": truncate(body, 4000), "color": 0x5865F2 }] }),
            ))
        }
        "lark" => Ok(OutgoingRequest::json(
            value(&cfg.webhook_url),
            json!({
                "msg_type": "interactive",
                "card": {
                    "header": { "title": { "tag": "plain_text", "content": subject }, "template": "blue" },
                    "elements": [{ "tag": "markdown", "content": truncate(body, 3000) }],
                },
            }),
        )),
        "gotify" => {
            let title = if decorated {
                format!("🔔 {subject}")
            } else {
                subject.to_string()
            };
            Ok(OutgoingRequest::json(
                format!("{}/message", value(&cfg.server_url).trim_end_matches('/')),
                json!({
                    "title": title,
                    "message": body,
                    "priority": cfg.priority.unwrap_or(5),
                    "extras": { "client::display": { "contentType": "text/plain" } },
                }),
            )
            .header("X-Gotify-Key", value(&cfg.app_token)))
        }
        "ntfy" => {
            // JSON publishing keeps titles with non-ASCII characters out of HTTP headers.
            let mut request = OutgoingRequest::json(
                value(&cfg.server_url).trim_end_matches('/'),
                json!({
                    "topic": value(&cfg.topic),
                    "title": subject,
                    "message": body,
                    "priority": cfg.priority.unwrap_or(3),
                    "tags": ["bell"],
                }),
            );
            if let Some(token) = Some(value(&cfg.access_token)).filter(|t| !t.is_empty()) {
                request = request.header("Authorization", format!("Bearer {token}"));
            }

            Ok(request)
        }
        "mattermost" => {
            let mut payload = json!({ "text": format!("**{subject}**\n\n{body}"), "username": "OpenOxide" });
            if let Some(channel) = Some(value(&cfg.channel)).filter(|c| !c.is_empty()) {
                payload["channel"] = json!(format!("#{}", channel.trim_start_matches('#')));
            }

            Ok(OutgoingRequest::json(value(&cfg.webhook_url), payload))
        }
        "pushover" => {
            let priority = cfg.priority.unwrap_or(0);
            let mut fields = vec![
                ("token".to_string(), value(&cfg.api_token).to_string()),
                ("user".to_string(), value(&cfg.user_key).to_string()),
                ("title".to_string(), truncate(subject, 250)),
                ("message".to_string(), truncate(body, 1024)),
                ("priority".to_string(), priority.to_string()),
            ];
            if priority == 2 {
                fields.push(("retry".to_string(), cfg.retry.unwrap_or(30).to_string()));
                fields.push(("expire".to_string(), cfg.expire.unwrap_or(3600).to_string()));
            }

            Ok(OutgoingRequest {
                url: "https://api.pushover.net/1/messages.json".to_string(),
                headers: Vec::new(),
                body: RequestBody::Form(fields),
            })
        }
        "custom" => {
            let mut payload = json!({ "title": subject, "message": body });
            if let Some(event) = alert.event {
                payload["event"] = json!(event.key());
            }
            let mut request = OutgoingRequest::json(value(&cfg.webhook_url), payload);
            for header in cfg.headers.iter().flatten() {
                request = request.header(header.key.trim(), header.value.as_deref().unwrap_or_default());
            }

            Ok(request)
        }
        "resend" => {
            let (key, from) = (value(&cfg.api_key), value(&cfg.from_address));
            let to = recipients(value(&cfg.to_addresses));
            if key.is_empty() || from.is_empty() || to.is_empty() {
                return Err("Resend alert requires api_key, from_address, and to_addresses.".to_string());
            }

            let from = mail::sender(from, cfg.from_name.as_deref())?.to_string();

            Ok(OutgoingRequest::json(
                "https://api.resend.com/emails",
                json!({ "from": from, "to": to, "subject": subject, "text": body }),
            )
            .header("Authorization", format!("Bearer {key}")))
        }
        "sms" => {
            let (key, from, to) = (value(&cfg.api_key), value(&cfg.from_number), value(&cfg.to_number));
            if key.is_empty() || from.is_empty() || to.is_empty() {
                return Err("Telnyx SMS alert requires api_key, from_number, and to_number.".to_string());
            }

            Ok(OutgoingRequest::json(
                "https://api.telnyx.com/v2/messages",
                json!({ "from": from, "to": to, "text": format!("{subject}: {body}") }),
            )
            .header("Authorization", format!("Bearer {key}")))
        }
        other => Err(format!("Unsupported notification channel: {other}")),
    }
}

fn require<'a>(cfg_value: &'a Option<String>, label: &str, field: &str) -> Result<&'a str, (String, String)> {
    let text = value(cfg_value);
    if text.is_empty() {
        return Err((field.to_string(), format!("{label} is required.")));
    }

    Ok(text)
}

fn web_url(cfg_value: &Option<String>, label: &str, field: &str) -> Result<(), (String, String)> {
    let url = require(cfg_value, label, field)?;
    if !(url.starts_with("http://") || url.starts_with("https://")) || url.contains(char::is_whitespace) {
        return Err((field.to_string(), format!("{label} must be an http(s) URL.")));
    }

    Ok(())
}

fn emails(cfg_value: &Option<String>, label: &str, field: &str) -> Result<(), (String, String)> {
    for address in recipients(value(cfg_value)) {
        let valid = address.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty() && domain.contains('.') && !address.contains(char::is_whitespace)
        });
        if !valid {
            return Err((
                field.to_string(),
                format!("{label}: \"{address}\" is not a valid email address."),
            ));
        }
    }

    Ok(())
}

fn phone_number(number: &str, label: &str, field: &str) -> Result<(), (String, String)> {
    let valid = number.strip_prefix('+').is_some_and(|digits| {
        (7..=15).contains(&digits.len()) && !digits.starts_with('0') && digits.chars().all(|c| c.is_ascii_digit())
    });
    if !valid {
        return Err((
            field.to_string(),
            format!("{label} must be in international format, like +15555550100."),
        ));
    }

    Ok(())
}

fn in_range(
    number: Option<i32>,
    range: std::ops::RangeInclusive<i32>,
    label: &str,
    field: &str,
) -> Result<(), (String, String)> {
    match number {
        Some(n) if !range.contains(&n) => Err((
            field.to_string(),
            format!("{label} must be between {} and {}.", range.start(), range.end()),
        )),
        _ => Ok(()),
    }
}

/// Checks `cfg` for `kind`, returning the offending field and message. Secrets must already be merged in.
pub fn validate(kind: &str, cfg: &NotificationChannelConfig) -> Result<(), (String, String)> {
    match kind {
        "slack" => {
            if value(&cfg.webhook_url).is_empty() {
                require(&cfg.bot_token, "Webhook URL or Bot Token", "webhook_url")?;
                require(&cfg.channel_id, "Channel ID", "channel_id")?;
            } else {
                web_url(&cfg.webhook_url, "Webhook URL", "webhook_url")?;
            }
        }
        "telegram" => {
            let token = require(&cfg.bot_token, "Bot Token", "bot_token")?;
            if token.contains(['/', '?', '#']) || token.contains(char::is_whitespace) {
                return Err(("bot_token".to_string(), "Bot Token is not valid.".to_string()));
            }
            require(&cfg.chat_id, "Chat ID", "chat_id")?;
        }
        "discord" | "lark" | "mattermost" => web_url(&cfg.webhook_url, "Webhook URL", "webhook_url")?,
        "smtp" => {
            require(&cfg.smtp_host, "SMTP server", "smtp_host")?;
            require(&cfg.from_address, "From address", "from_address")?;
            in_range(cfg.smtp_port, 1..=65535, "SMTP port", "smtp_port")?;
            emails(&cfg.from_address, "From address", "from_address")?;
            require(&cfg.to_addresses, "To addresses", "to_addresses")?;
            emails(&cfg.to_addresses, "To addresses", "to_addresses")?;
        }
        "resend" => {
            require(&cfg.api_key, "API key", "api_key")?;
            require(&cfg.from_address, "From address", "from_address")?;
            emails(&cfg.from_address, "From address", "from_address")?;
            require(&cfg.to_addresses, "To addresses", "to_addresses")?;
            emails(&cfg.to_addresses, "To addresses", "to_addresses")?;
        }
        "gotify" => {
            web_url(&cfg.server_url, "Server URL", "server_url")?;
            require(&cfg.app_token, "App Token", "app_token")?;
            in_range(cfg.priority, 1..=10, "Priority", "priority")?;
        }
        "ntfy" => {
            web_url(&cfg.server_url, "Server URL", "server_url")?;
            let topic = require(&cfg.topic, "Topic", "topic")?;
            if topic.contains(['/', '?', '#']) || topic.contains(char::is_whitespace) {
                return Err((
                    "topic".to_string(),
                    "Topic must not contain slashes or spaces.".to_string(),
                ));
            }
            in_range(cfg.priority, 1..=5, "Priority", "priority")?;
        }
        "pushover" => {
            require(&cfg.api_token, "API Token", "api_token")?;
            require(&cfg.user_key, "User Key", "user_key")?;
            in_range(cfg.priority, -2..=2, "Priority", "priority")?;
            if cfg.priority == Some(2) {
                in_range(cfg.retry, 30..=i32::MAX, "Retry", "retry")?;
                in_range(cfg.expire, 1..=10800, "Expire", "expire")?;
            }
        }
        "custom" => {
            web_url(&cfg.webhook_url, "Endpoint URL", "webhook_url")?;
            for header in cfg.headers.iter().flatten() {
                let name = header.key.trim();
                let valid_name = !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
                if !valid_name {
                    return Err(("headers".to_string(), format!("\"{name}\" is not a valid header name.")));
                }
                if header.value.as_deref().is_some_and(|v| v.contains(['\r', '\n'])) {
                    return Err(("headers".to_string(), format!("Header {name} contains a line break.")));
                }
            }
        }
        "sms" => {
            require(&cfg.api_key, "API key", "api_key")?;
            let from = require(&cfg.from_number, "From number", "from_number")?;
            // Carriers also issue 5 and 6 digit short codes to send from...
            let short_code = matches!(from.len(), 5 | 6) && from.chars().all(|c| c.is_ascii_digit());
            if !short_code {
                phone_number(from, "From number", "from_number")?;
            }
            let to = require(&cfg.to_number, "To number", "to_number")?;
            phone_number(to, "To number", "to_number")?;
        }
        other => return Err(("kind".to_string(), format!("Unsupported notification channel: {other}"))),
    }

    Ok(())
}
