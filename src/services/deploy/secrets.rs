use std::collections::BTreeMap;

use super::engine::Engine;
use crate::models::{Service, ServiceKind};

/// Reads `.env` text the way dotenv does: `export ` prefixes, matching quotes around a value and a
/// ` #` comment after an unquoted one are dropped, so none of them reach the container. A `\'`
/// inside single quotes is an apostrophe, which is how vault secrets are written back.
pub(super) fn parse_env_pairs(env_text: &str) -> BTreeMap<String, String> {
    env_text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| line.strip_prefix("export ").unwrap_or(line).split_once('='))
        .map(|(key, value)| (key.trim().to_string(), env_value(value.trim())))
        .filter(|(key, _)| !key.is_empty())
        .collect()
}

fn env_value(value: &str) -> String {
    for quote in ['"', '\''] {
        if let Some(inner) = value.strip_prefix(quote).and_then(|rest| rest.strip_suffix(quote)) {
            return match quote {
                '\'' => inner.replace("\\'", "'"),
                _ => inner.to_string(),
            };
        }
    }
    match value.find(" #") {
        Some(at) => value[..at].trim_end().to_string(),
        None => value.to_string(),
    }
}

/// Shared environment variables first, so the service's own lines win.
pub fn merge_env(shared: Option<&str>, local: Option<&str>) -> String {
    [shared, local].into_iter().flatten().collect::<Vec<_>>().join("\n")
}

fn is_sensitive(key: &str) -> bool {
    let key = key.to_ascii_uppercase();
    [
        "PASS",
        "SECRET",
        "TOKEN",
        "KEY",
        "AUTH",
        "CREDENTIAL",
        "DSN",
        "_URL",
        "_URI",
    ]
    .iter()
    .any(|marker| key.contains(marker))
}

/// Every value that must never reach a deployment log.
pub(crate) fn secret_values(service: &Service, env_text: &str) -> Vec<String> {
    let unquote = |value: &str| value.trim().trim_matches(['"', '\'']).to_string();
    // Compose files may spell values inline, as `KEY: value` or `- KEY=value`.
    let inline = service
        .compose_yaml
        .iter()
        .flat_map(|yaml| yaml.lines())
        .filter_map(|line| {
            let line = line.trim().trim_start_matches("- ").trim_matches(['"', '\'']);
            line.split_once(['=', ':'])
        })
        .filter(|(key, _)| is_sensitive(key))
        .map(|(_, value)| unquote(value));
    // Short values under harmless names (`true`, `app`) would shred the log if masked.
    let env = parse_env_pairs(env_text)
        .into_iter()
        .map(|(key, value)| (is_sensitive(&key), unquote(&value)))
        .filter(|(sensitive, value)| *sensitive || value.len() >= 8)
        .map(|(_, value)| value);
    let password = service
        .db_password_encrypted
        .as_ref()
        .map(|password| password.as_str().to_string());
    let repo_credentials = service
        .repo_url
        .as_deref()
        .and_then(|url| url.split_once("://"))
        .and_then(|(_, rest)| rest.split('/').next()?.rsplit_once('@'))
        .map(|(credentials, _)| credentials.to_string());

    env.chain(inline)
        .chain(password)
        .chain(repo_credentials)
        .filter(|value| value.len() >= 3)
        .collect()
}

/// Whether a password must be generated: the image refuses to boot without one, or (Redis) would run open to the network.
pub(crate) fn needs_password(service: &Service, env_text: &str) -> bool {
    if service.kind != ServiceKind::Database
        || service
            .db_password_encrypted
            .as_ref()
            .is_some_and(|password| !password.as_str().is_empty())
    {
        return false;
    }
    let Ok(engine) = Engine::of(service.db_kind.as_deref(), service.image.as_deref()) else {
        return false;
    };
    if matches!(engine, Engine::Redis) {
        return true;
    }
    let accepted = engine.password_variables();
    let env = parse_env_pairs(env_text);

    !accepted.is_empty() && !accepted.iter().any(|key| env.contains_key(*key))
}

pub(crate) fn generate_password() -> String {
    laravel::str::random(32)
}
