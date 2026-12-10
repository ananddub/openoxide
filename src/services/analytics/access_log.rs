use std::net::IpAddr;

use cronexpr::jiff::Timestamp;
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub at: i64,
    pub router: String,
    pub host: String,
    pub path: String,
    pub status: u16,
    pub bytes_sent: i64,
    pub duration_ms: i64,
    pub country_header: Option<String>,
    pub client_ips: Vec<IpAddr>,
}

/// `None` for anything that is not a complete request record.
pub fn parse(line: &str) -> Option<Entry> {
    let record: Value = serde_json::from_str(line).ok()?;
    let object = record.as_object()?;
    let text = |key: &str| object.get(key).and_then(Value::as_str).unwrap_or_default();
    // Traefik canonicalizes header names (`Cf-Ipcountry`), so match them without case.
    let header = |name: &str| {
        object.iter().find_map(|(key, value)| {
            let found = key.strip_prefix("request_")?.eq_ignore_ascii_case(name);
            value.as_str().filter(|_| found)
        })
    };
    let number = |key: &str| object.get(key).and_then(Value::as_i64).unwrap_or(0);

    let started = [text("StartUTC"), text("time")]
        .into_iter()
        .find_map(|at| at.parse::<Timestamp>().ok())?;
    let status = u16::try_from(object.get("DownstreamStatus")?.as_u64()?).ok()?;

    let forwarded = header("X-Forwarded-For").and_then(|list| list.split(',').next());
    let client_ips = [forwarded, header("X-Real-Ip"), Some(text("ClientHost"))]
        .into_iter()
        .flatten()
        .filter_map(|ip| ip.trim().parse().ok())
        .collect();

    let host = text("RequestHost");
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let path = text("RequestPath").split('?').next().unwrap_or_default();

    Some(Entry {
        at: started.as_second(),
        router: text("RouterName").to_string(),
        host: host.to_ascii_lowercase(),
        path: if path.is_empty() { "/" } else { path }.chars().take(255).collect(),
        status,
        bytes_sent: number("DownstreamContentSize").max(0),
        // `Duration` is in nanoseconds.
        duration_ms: (number("Duration").max(0) + 500_000) / 1_000_000,
        country_header: header("CF-IPCountry").map(str::to_string),
        client_ips,
    })
}
