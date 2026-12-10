use std::time::Duration;

use laravel::http::client;

const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

fn v2_url(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches("https://").trim_start_matches("http://");
    let host = trimmed.split('/').next().unwrap_or(trimmed);
    if host.eq_ignore_ascii_case("docker.io") || host.eq_ignore_ascii_case("index.docker.io") {
        "https://registry-1.docker.io/v2/".to_string()
    } else if raw.trim().starts_with("http://") {
        format!("http://{host}/v2/")
    } else {
        format!("https://{host}/v2/")
    }
}

pub async fn probe_registry(registry_url: &str, username: &str, password: &str) -> Result<String, String> {
    let url = v2_url(registry_url);

    let res = client::get(&url)
        .timeout(PROBE_TIMEOUT)
        .basic_auth(username.trim(), password)
        .await
        .map_err(|e| format!("Registry connection failed: {e}"))?;

    match res.status().as_u16() {
        200 => Ok(format!("Signed in to the registry at {url}.")),
        // Hosted registries answer with a token challenge; the credentials are checked by its issuer.
        401 => match res.header("www-authenticate").and_then(token_url) {
            Some(token) => {
                let issued = client::get(&token)
                    .timeout(PROBE_TIMEOUT)
                    .basic_auth(username.trim(), password)
                    .await
                    .map_err(|e| format!("Registry token request failed: {e}"))?;
                match issued.status().as_u16() {
                    200 => Ok(format!("Signed in to the registry at {url}.")),
                    status => Err(format!("Registry rejected the credentials (HTTP {status}).")),
                }
            }
            None => Err("Registry rejected the credentials (HTTP 401).".to_string()),
        },
        status => Err(format!("Registry returned HTTP {status}.")),
    }
}

/// The token endpoint named by a `Bearer realm="…",service="…"` challenge.
fn token_url(challenge: &str) -> Option<String> {
    let parameters = challenge.strip_prefix("Bearer ")?;
    let value = |name: &str| {
        let start = parameters.find(&format!("{name}=\""))? + name.len() + 2;
        parameters[start..].split('"').next()
    };
    let realm = value("realm")?;
    Some(match value("service") {
        Some(service) => format!("{realm}?service={}", service.replace(' ', "%20")),
        None => realm.to_string(),
    })
}
