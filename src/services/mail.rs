use std::time::Duration;

use laravel::http::client;
use lettre::message::Mailbox;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

use crate::services::notifications::NotificationChannelConfig;

async fn read_smtp_response(reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>) -> Result<(u16, String), String> {
    let mut full = String::new();
    let mut code = 0u16;

    loop {
        let mut line = String::new();
        let n = tokio::time::timeout(Duration::from_secs(8), reader.read_line(&mut line))
            .await
            .map_err(|_| "SMTP server timed out waiting for response.".to_string())?
            .map_err(|e| format!("SMTP read error: {e}"))?;

        if n == 0 {
            return Err("SMTP server closed connection unexpectedly.".to_string());
        }

        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        full.push_str(trimmed);
        full.push('\n');

        if trimmed.len() >= 3
            && let Ok(parsed) = trimmed[..3].parse::<u16>()
        {
            code = parsed;
            if trimmed.as_bytes().get(3) == Some(&b' ') || trimmed.len() == 3 {
                break;
            }
        } else {
            break;
        }
    }

    Ok((code, full.trim().to_string()))
}

pub async fn probe_smtp(host: &str, port: i32, _username: &str, _password: &str) -> Result<String, String> {
    let host = host.trim();
    if host.is_empty() {
        return Err("SMTP host is required.".to_string());
    }
    let port_u16 = u16::try_from(port).map_err(|_| "Invalid SMTP port.".to_string())?;
    let addr = format!("{host}:{port_u16}");

    let stream = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(&addr))
        .await
        .map_err(|_| format!("Connection to {addr} timed out."))?
        .map_err(|e| format!("Could not connect to {addr}: {e}"))?;

    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    let (banner_code, banner) = read_smtp_response(&mut reader).await?;
    if banner_code != 220 {
        return Err(format!("Unexpected SMTP greeting ({banner_code}): {banner}"));
    }

    write_half
        .write_all(b"EHLO openoxide.local\r\n")
        .await
        .map_err(|e| format!("SMTP write failed: {e}"))?;

    let (ehlo_code, ehlo) = read_smtp_response(&mut reader).await?;
    let _ = write_half.write_all(b"QUIT\r\n").await;

    if ehlo_code != 250 {
        return Err(format!("SMTP EHLO failed ({ehlo_code}): {ehlo}"));
    }

    let first_line = banner.lines().next().unwrap_or("SMTP ready");
    Ok(format!("Connected to {addr} — {first_line}"))
}

/// The framework has no SMTP transport, so alerts for an SMTP channel are sent with `lettre`.
pub async fn send_smtp(cfg: &NotificationChannelConfig, subject: &str, body: &str) -> Result<(), String> {
    let field = |value: &Option<String>| value.as_deref().unwrap_or_default().trim().to_string();
    let host = field(&cfg.smtp_host);
    let from = field(&cfg.from_address);
    let recipients = field(&cfg.to_addresses);
    if host.is_empty() || from.is_empty() || recipients.is_empty() {
        return Err("SMTP alert requires smtp_host, from_address, and to_addresses.".to_string());
    }
    let port = u16::try_from(cfg.smtp_port.unwrap_or(587)).map_err(|_| "Invalid SMTP port.".to_string())?;

    let address = |value: &str| {
        value
            .parse::<Mailbox>()
            .map_err(|e| format!("Invalid email address \"{value}\": {e}"))
    };
    let mut message = Message::builder().from(address(&from)?).subject(subject);
    for recipient in recipients.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        message = message.to(address(recipient)?);
    }
    let message = message
        .body(body.to_string())
        .map_err(|e| format!("Could not build the email: {e}"))?;

    let tls = |e| format!("SMTP TLS setup failed: {e}");
    let mut transport = match field(&cfg.encryption).as_str() {
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host),
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&host).map_err(tls)?,
        // Implicit TLS has its own port; everywhere else the connection is upgraded when offered.
        _ if port == 465 => AsyncSmtpTransport::<Tokio1Executor>::relay(&host).map_err(tls)?,
        _ => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&host)
            .tls(Tls::Opportunistic(TlsParameters::new(host.clone()).map_err(tls)?)),
    }
    .port(port)
    .timeout(Some(Duration::from_secs(10)));
    let username = field(&cfg.username);
    if !username.is_empty() {
        transport = transport.credentials(Credentials::new(username, field(&cfg.password)));
    }

    transport
        .build()
        .send(message)
        .await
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
            probe_smtp(
                probe.smtp_host.unwrap_or(""),
                probe.smtp_port,
                probe.username.unwrap_or(""),
                probe.password.unwrap_or(""),
            )
            .await
        }
    }
}
