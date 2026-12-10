use std::time::Duration;

use laravel::http::client::{self, PendingRequest};

use crate::models::VaultProvider;

const PREFIX: &str = "${{vault.";

/// Replaces every `${{vault.<provider>.<path>:<field>}}` in the values of `env_text`, returning the
/// new text and the secrets it now holds. `dotenv` quotes them for a file Docker Compose parses.
pub async fn resolve_references(user_id: u64, env_text: &str, dotenv: bool) -> Result<(String, Vec<String>), String> {
    if !env_text.contains(PREFIX) {
        return Ok((env_text.to_string(), Vec::new()));
    }
    let providers = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user_id))
        .get()
        .await
        .map_err(|e| format!("Could not load vault providers: {e}"))?;

    let lines: Vec<&str> = env_text.lines().collect();
    let key_of = |line: &str| {
        let line = line.trim();
        let (key, _) = line.split_once('=').filter(|_| !line.starts_with('#'))?;
        Some(key.trim().to_string())
    };
    let mut resolved = Vec::with_capacity(lines.len());
    let mut secrets = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(key) = key_of(line).filter(|_| line.contains(PREFIX)) else {
            resolved.push(line.to_string());
            continue;
        };
        // An overridden line never reaches the container, so a stale reference in it must not fail.
        if lines[index + 1..]
            .iter()
            .any(|later| key_of(later).as_ref() == Some(&key))
        {
            continue;
        }
        let mut value = line.split_once('=').map_or("", |(_, value)| value.trim()).to_string();
        if dotenv {
            value = unquote(&value).to_string();
        }
        let mut from = 0;
        while let Some(start) = value[from..].find(PREFIX).map(|at| at + from) {
            let inner = start + PREFIX.len();
            let end = value[inner..]
                .find("}}")
                .map(|at| at + inner)
                .ok_or_else(|| format!("{key}: unterminated vault reference."))?;
            let secret = read_reference(&providers, &value[inner..end])
                .await
                .map_err(|error| format!("{key}: {error}"))?;
            if secret.contains(['\n', '\r']) {
                return Err(format!(
                    "{key}: multi-line vault secrets cannot be passed as a variable."
                ));
            }
            value.replace_range(start..end + 2, &secret);
            from = start + secret.len();
            secrets.push(secret);
        }
        if dotenv && value.contains(['$', '#', '"', '\'', '\\', ' ']) {
            value = format!("'{}'", value.replace('\'', "\\'"));
        }
        resolved.push(format!("{key}={value}"));
    }

    Ok((resolved.join("\n"), secrets))
}

fn unquote(value: &str) -> &str {
    ['"', '\'']
        .iter()
        .find_map(|&quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value)
}

async fn read_reference(providers: &[VaultProvider], reference: &str) -> Result<String, String> {
    let (provider, secret) = providers
        .iter()
        .find_map(|provider| {
            let secret = reference.strip_prefix(&provider.name)?.strip_prefix('.')?;
            Some((provider, secret))
        })
        .ok_or_else(|| format!("no vault provider matches \"{reference}\"."))?;
    if !provider.provider_type.eq_ignore_ascii_case("HASHICORP") {
        return Err(format!(
            "reading secrets from {} is not supported yet; only HashiCorp Vault / OpenBao is.",
            provider.provider_type
        ));
    }
    let (path, field) = secret
        .rsplit_once(':')
        .filter(|(path, field)| !path.is_empty() && !field.is_empty())
        .ok_or_else(|| format!("expected <path>:<field> after the provider name, got \"{secret}\"."))?;
    if path.contains(['?', '#', '%']) || path.split('/').any(|part| part == "..") {
        return Err(format!("invalid secret path \"{path}\"."));
    }
    let base = provider
        .api_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| format!("vault provider {} has no API URL.", provider.name))?;
    let mount = provider
        .config_json
        .as_deref()
        .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok())
        .and_then(|config| {
            config["mount"]
                .as_str()
                .map(|mount| mount.trim_matches('/').to_string())
        })
        .filter(|mount| !mount.is_empty())
        .unwrap_or_else(|| "secret".to_string());

    let url = format!(
        "{}/v1/{mount}/data/{}",
        base.trim_end_matches('/'),
        path.trim_matches('/')
    );
    let response = hashicorp_get(&url, &provider.auth_token, provider.namespace.as_deref())
        .await
        .map_err(|e| format!("could not reach {}: {e}", provider.name))?;
    if !response.successful() {
        return Err(format!(
            "{} returned HTTP {} for secret \"{path}\".",
            provider.name,
            response.status().as_u16()
        ));
    }
    let body: serde_json::Value = response
        .json()
        .map_err(|e| format!("{} sent an unreadable response: {e}", provider.name))?;
    match &body["data"]["data"][field] {
        serde_json::Value::Null => Err(format!("secret \"{path}\" has no field \"{field}\".")),
        serde_json::Value::String(value) => Ok(value.clone()),
        value => Ok(value.to_string()),
    }
}

fn hashicorp_get(url: &str, token: &str, namespace: Option<&str>) -> PendingRequest {
    let mut request = client::get(url)
        .timeout(Duration::from_secs(10))
        .header("X-Vault-Token", token.trim());
    if let Some(namespace) = namespace.map(str::trim).filter(|s| !s.is_empty()) {
        request = request.header("X-Vault-Namespace", namespace);
    }
    request
}

pub async fn probe_endpoint(
    provider_type: &str,
    api_url: Option<&str>,
    auth_token: &str,
    namespace: Option<&str>,
) -> Result<String, String> {
    let kind = provider_type.trim().to_ascii_uppercase();
    let probe_url = match kind.as_str() {
        "HASHICORP" => {
            let base = api_url
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "API URL is required for HashiCorp Vault.".to_string())?;
            format!("{}/v1/auth/token/lookup-self", base.trim_end_matches('/'))
        }
        "DOPPLER" => "https://api.doppler.com/v3/configs".to_string(),
        "INFISICAL" => {
            let base = api_url
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("https://app.infisical.com");
            format!("{}/api/status", base.trim_end_matches('/'))
        }
        _ => {
            let Some(base) = api_url.map(str::trim).filter(|s| !s.is_empty()) else {
                return Ok(format!("{kind} configuration looks valid."));
            };
            base.to_string()
        }
    };

    let req = if kind == "HASHICORP" {
        hashicorp_get(&probe_url, auth_token, namespace)
    } else {
        let req = client::get(&probe_url).timeout(Duration::from_secs(10));
        if auth_token.is_empty() {
            req
        } else {
            req.header("Authorization", format!("Bearer {auth_token}"))
        }
    };

    let res = req.await.map_err(|e| format!("Vault connection failed: {e}"))?;

    let status = res.status().as_u16();
    if status < 400 {
        Ok(format!("Connected to {kind} (HTTP {status})."))
    } else {
        Err(format!("Vault endpoint returned HTTP {status}."))
    }
}
