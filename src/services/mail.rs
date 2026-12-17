use std::time::Duration;

use laravel::http::client;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde_json::json;

use crate::services::notifications::NotificationChannelConfig;

/// Lettre's own timeout does not cover a server that accepts the connection and never greets.
const SMTP_LIMIT: Duration = Duration::from_secs(20);

fn filled(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or_default().trim()
}

/// `address` with the display name alerts are sent under, if there is one.
pub fn sender(address: &str, name: Option<&str>) -> Result<Mailbox, String> {
    let mut mailbox = mailbox(address)?;
    if let Some(name) = name.map(str::trim).filter(|name| !name.is_empty()) {
        mailbox.name = Some(name.to_string());
    }

    Ok(mailbox)
}

fn mailbox(address: &str) -> Result<Mailbox, String> {
    address
        .trim()
        .parse()
        .map_err(|e| format!("Invalid email address \"{address}\": {e}"))
}

/// TLS is required unless encryption is explicitly `none`, so credentials never fall back to plaintext.
fn smtp_transport(cfg: &NotificationChannelConfig) -> Result<AsyncSmtpTransport<Tokio1Executor>, String> {
    let host = filled(&cfg.smtp_host);
    if host.is_empty() {
        return Err("SMTP host is required.".to_string());
    }
    let port = u16::try_from(cfg.smtp_port.unwrap_or(587)).map_err(|_| "Invalid SMTP port.".to_string())?;

    let parameters = || TlsParameters::new(host.to_string()).map_err(|e| format!("SMTP TLS setup failed: {e}"));
    let tls = match filled(&cfg.encryption) {
        "none" => Tls::None,
        "tls" => Tls::Wrapper(parameters()?),
        // Port 465 speaks TLS from the first byte, so there is nothing to upgrade...
        _ if port == 465 => Tls::Wrapper(parameters()?),
        _ => Tls::Required(parameters()?),
    };
    let mut transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)
        .tls(tls)
        .port(port)
        .timeout(Some(Duration::from_secs(10)));
    let username = filled(&cfg.username);
    if !username.is_empty() {
        let password = filled(&cfg.password);
        transport = transport.credentials(Credentials::new(username.to_string(), password.to_string()));
    }

    Ok(transport.build())
}

/// Signs in and sends a test message; without recipients it stops after signing in.
pub async fn probe_smtp(cfg: &NotificationChannelConfig) -> Result<String, String> {
    let server = format!("{}:{}", filled(&cfg.smtp_host), cfg.smtp_port.unwrap_or(587));
    let recipients = filled(&cfg.to_addresses);
    if !recipients.is_empty() {
        send_smtp(
            cfg,
            "OpenOxide — SMTP Connection Test",
            "Your SMTP connection is working.",
        )
        .await?;

        return Ok(format!("Test email sent via {server} to {recipients}."));
    }

    let connected = tokio::time::timeout(SMTP_LIMIT, smtp_transport(cfg)?.test_connection())
        .await
        .map_err(|_| format!("SMTP server {server} did not answer in time."))?
        .map_err(|e| format!("SMTP connection to {server} failed: {e}"))?;
    if !connected {
        return Err(format!("SMTP server {server} stopped responding."));
    }
    let done = if filled(&cfg.username).is_empty() {
        "Connected to"
    } else {
        "Signed in to"
    };

    Ok(format!("{done} {server}. No test email was sent without a To address."))
}

/// The framework has no SMTP transport, so alerts for an SMTP channel are sent with `lettre`.
pub async fn send_smtp(cfg: &NotificationChannelConfig, subject: &str, body: &str) -> Result<(), String> {
    let from = filled(&cfg.from_address);
    let recipients = filled(&cfg.to_addresses);
    if filled(&cfg.smtp_host).is_empty() || from.is_empty() || recipients.is_empty() {
        return Err("SMTP alert requires smtp_host, from_address, and to_addresses.".to_string());
    }

    let mut message = Message::builder()
        .from(sender(from, cfg.from_name.as_deref())?)
        .subject(subject);
    for recipient in recipients.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        message = message.to(mailbox(recipient)?);
    }
    let message = message
        .body(body.to_string())
        .map_err(|e| format!("Could not build the email: {e}"))?;

    tokio::time::timeout(SMTP_LIMIT, smtp_transport(cfg)?.send(message))
        .await
        .map_err(|_| "SMTP send failed: the server did not answer in time.".to_string())?
        .map(drop)
        .map_err(|e| format!("SMTP send failed: {e}"))
}

pub async fn probe_resend(api_key: &str, from_address: &str, to_addresses: Option<&str>) -> Result<String, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("Resend API key is required.".to_string());
    }

    if let Some(to_raw) = to_addresses.map(str::trim).filter(|s| !s.is_empty()) {
        let recipients: Vec<&str> = to_raw.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
        if !recipients.is_empty() {
            let res = client::post("https://api.resend.com/emails")
                .timeout(Duration::from_secs(10))
                .header("Authorization", format!("Bearer {key}"))
                .json(json!({
                    "from": from_address.trim(),
                    "to": recipients,
                    "subject": "OpenOxide — Mail Connection Test",
                    "text": "Your Resend mail provider is connected and working."
                }))
                .await
                .map_err(|e| format!("Resend API request failed: {e}"))?;

            let status = res.status().as_u16();
            if status == 200 || status == 201 {
                return Ok(format!("Test email sent via Resend to {to_raw}."));
            }
            let body = res.text();
            return Err(format!("Resend returned HTTP {status}: {body}"));
        }
    }

    let res = client::get("https://api.resend.com/domains")
        .timeout(Duration::from_secs(10))
        .header("Authorization", format!("Bearer {key}"))
        .await
        .map_err(|e| format!("Resend API request failed: {e}"))?;

    let status = res.status().as_u16();
    if status == 200 {
        Ok("Resend API key verified (HTTP 200).".to_string())
    } else {
        let body = res.text();
        Err(format!("Resend returned HTTP {status}: {body}"))
    }
}

pub struct MailProbe<'a> {
    pub kind: &'a str,
    pub smtp_host: Option<&'a str>,
    pub smtp_port: i32,
    pub username: Option<&'a str>,
    pub password: Option<&'a str>,
    pub api_key: Option<&'a str>,
    pub from_address: &'a str,
    pub to_addresses: Option<&'a str>,
}

pub async fn probe_mail_provider(probe: MailProbe<'_>) -> Result<String, String> {
    match probe.kind {
        "resend" => probe_resend(probe.api_key.unwrap_or(""), probe.from_address, probe.to_addresses).await,
        _ => {
            let owned = |value: Option<&str>| value.map(str::to_string);
            probe_smtp(&NotificationChannelConfig {
                smtp_host: owned(probe.smtp_host),
                smtp_port: Some(probe.smtp_port),
                username: owned(probe.username),
                password: owned(probe.password),
                from_address: owned(Some(probe.from_address)),
                to_addresses: owned(probe.to_addresses),
                ..Default::default()
            })
            .await
        }
    }
}
