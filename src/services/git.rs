use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use laravel::http::client::{self, PendingRequest};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct GithubManifestConversion {
    pub id: u64,
    pub name: Option<String>,
    pub slug: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub pem: Option<String>,
    pub webhook_secret: Option<String>,
    pub owner: Option<GithubAccount>,
}

pub fn setting<'a>(config: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    config
        .get(key)
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
}

/// The provider's web address, defaulting to its public host and to `https://`.
pub fn base_url(kind: &str, url: Option<&str>) -> Option<String> {
    let default = match kind {
        "github" => "https://github.com",
        "gitlab" => "https://gitlab.com",
        "gitea" => "https://gitea.com",
        "bitbucket" => "https://bitbucket.org",
        _ => return None,
    };
    let url = url
        .map(|url| url.trim().trim_end_matches('/'))
        .filter(|url| !url.is_empty())
        .unwrap_or(default);

    Some(if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    })
}

/// Where the panel calls the API: a self-hosted GitLab or Gitea may only be reachable internally.
pub fn api_url(kind: &str, url: Option<&str>, config: &BTreeMap<String, String>) -> String {
    base_url(kind, internal_url(kind, config).or(url)).unwrap_or_default()
}

pub fn internal_url<'a>(kind: &str, config: &'a BTreeMap<String, String>) -> Option<&'a str> {
    setting(config, "internal_url").filter(|_| matches!(kind, "gitlab" | "gitea"))
}

/// A bare `https://host[:port]` naming a domain, so a secret can't be sent to an IP or `localhost`.
pub fn is_github_base_url(url: &str) -> bool {
    let Some(authority) = url.strip_prefix("https://") else {
        return false;
    };
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };

    port.is_none_or(|port| port.parse::<u16>().is_ok())
        && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        && host
            .rsplit_once('.')
            .is_some_and(|(_, tld)| tld.chars().any(|c| c.is_ascii_alphabetic()))
}

pub fn github_api_base(url: Option<&str>) -> Result<String, String> {
    let url = base_url("github", url).unwrap_or_default();
    if !is_github_base_url(&url) {
        return Err("The provider URL must be an https:// domain.".to_string());
    }
    let host = url.trim_start_matches("https://").to_ascii_lowercase();

    Ok(match host.as_str() {
        "github.com" | "www.github.com" => "https://api.github.com".to_string(),
        // GitHub Enterprise Cloud with data residency has an `api.` host rather than a path.
        _ if host.ends_with(".ghe.com") => format!("https://api.{host}"),
        _ => format!("{url}/api/v3"),
    })
}

pub fn github_app_jwt(config: &BTreeMap<String, String>) -> Result<String, String> {
    let (Some(app_id), Some(pem)) = (setting(config, "app_id"), setting(config, "private_key")) else {
        return Err("Add an access token or GitHub App credentials.".to_string());
    };

    #[derive(Serialize)]
    struct Claims<'a> {
        iat: i64,
        exp: i64,
        iss: &'a str,
    }

    let now = laravel::now().timestamp().as_second();
    // Backdated to tolerate clock drift; GitHub rejects lifetimes over ten minutes.
    let claims = Claims {
        iat: now - 60,
        exp: now + 540,
        iss: app_id,
    };
    let key = EncodingKey::from_rsa_pem(pem.as_bytes()).map_err(|_| "The GitHub App private key is invalid.")?;

    jsonwebtoken::encode(&Header::new(Algorithm::RS256), &claims, &key)
        .map_err(|_| "Could not sign the GitHub App request.".to_string())
}

pub async fn github_json<T: DeserializeOwned>(request: PendingRequest, token: &str) -> Result<T, String> {
    let response = request
        .timeout(Duration::from_secs(10))
        .header("User-Agent", "openoxide-laravel")
        .header("Accept", "application/vnd.github+json")
        .header("Authorization", format!("Bearer {token}"))
        .await
        .map_err(|e| format!("Could not reach GitHub: {e}"))?;

    if !response.successful() {
        return Err(format!("GitHub returned HTTP {}.", response.status().as_u16()));
    }

    response.json().map_err(|e| format!("Unexpected GitHub response: {e}"))
}

#[derive(Deserialize)]
struct Installation {
    id: u64,
}

#[derive(Deserialize)]
struct InstallationToken {
    token: String,
}

/// The GitHub user or organization a token or App installation acts for.
#[derive(Deserialize)]
pub struct GithubAccount {
    pub login: String,
    pub avatar_url: Option<String>,
    pub html_url: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
}

#[derive(Deserialize)]
struct AccountInstallation {
    account: Option<GithubAccount>,
}

pub async fn github_account(url: Option<&str>, cfg: &BTreeMap<String, String>) -> Result<GithubAccount, String> {
    let api = github_api_base(url)?;
    if let Some(token) = setting(cfg, "access_token") {
        return github_json(client::get(format!("{api}/user")), token).await;
    }

    let jwt = github_app_jwt(cfg)?;
    let installation = match configured_installation(cfg)? {
        Some(id) => {
            github_json::<AccountInstallation>(client::get(format!("{api}/app/installations/{id}")), &jwt).await?
        }
        None => {
            let request = client::get(format!("{api}/app/installations")).query([("per_page", 1)]);
            github_json::<Vec<AccountInstallation>>(request, &jwt)
                .await?
                .into_iter()
                .next()
                .ok_or("Install the GitHub App on an account or organization first.")?
        }
    };

    installation
        .account
        .ok_or_else(|| "GitHub did not return the installation account.".to_string())
}

pub async fn github_repository_installation(api: &str, jwt: &str, repository: &str) -> Result<u64, String> {
    let request = client::get(format!("{api}/repos/{repository}/installation"));

    Ok(github_json::<Installation>(request, jwt).await?.id)
}

pub async fn github_installation_token(api: &str, jwt: &str, installation: u64) -> Result<String, String> {
    let request = client::post(format!("{api}/app/installations/{installation}/access_tokens"));

    Ok(github_json::<InstallationToken>(request, jwt).await?.token)
}

pub fn configured_installation(config: &BTreeMap<String, String>) -> Result<Option<u64>, String> {
    setting(config, "installation_id")
        .map(|id| {
            id.parse()
                .map_err(|_| "The GitHub App installation ID is not a number.".to_string())
        })
        .transpose()
}

async fn status_of(url: &str, authorization: &str) -> Result<u16, String> {
    let response = client::get(url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", "openoxide-laravel")
        .header("Authorization", authorization)
        .await
        .map_err(|e| format!("Connection failed: {e}"))?;

    Ok(response.status().as_u16())
}

fn verdict(kind: &str, status: u16) -> Result<String, String> {
    match status {
        200..300 => Ok(format!("Connected to {kind} (HTTP {status}).")),
        401 | 403 => Err(format!(
            "Provider rejected the credentials or their scopes (HTTP {status})."
        )),
        _ => Err(format!("Provider returned HTTP {status}.")),
    }
}

async fn probe_github(url: Option<&str>, cfg: &BTreeMap<String, String>) -> Result<String, String> {
    let api = github_api_base(url)?;
    if let Some(token) = setting(cfg, "access_token") {
        return verdict(
            "github",
            status_of(&format!("{api}/user"), &format!("Bearer {token}")).await?,
        );
    }

    let jwt = github_app_jwt(cfg)?;
    let status = status_of(&format!("{api}/app"), &format!("Bearer {jwt}")).await?;
    let connected = verdict("github", status)?;
    if let Some(installation) = configured_installation(cfg)? {
        github_installation_token(&api, &jwt, installation).await?;
    } else {
        let request = client::get(format!("{api}/app/installations")).query([("per_page", 1)]);
        if github_json::<Vec<Installation>>(request, &jwt).await?.is_empty() {
            return Err("Install the GitHub App on an account or organization first.".to_string());
        }
    }

    Ok(connected)
}

pub const BITBUCKET_API: &str = "https://api.bitbucket.org/2.0";

/// Git refuses an email alongside an app password, so only a real username counts.
pub fn app_password_username(cfg: &BTreeMap<String, String>) -> Option<&str> {
    setting(cfg, "username").filter(|username| !username.contains('@'))
}

/// API tokens sign in with the account email; app passwords with the username.
pub fn bitbucket_authorization(cfg: &BTreeMap<String, String>) -> Result<String, String> {
    let (email, username) = (setting(cfg, "email"), setting(cfg, "username"));
    let basic = |user: &str, secret: &str| format!("Basic {}", STANDARD.encode(format!("{user}:{secret}")));

    match (setting(cfg, "api_token"), setting(cfg, "app_password")) {
        (Some(token), _) => Ok(match email.or(username) {
            Some(user) => basic(user, token),
            None => format!("Bearer {token}"),
        }),
        (None, Some(password)) => app_password_username(cfg)
            .map(|user| basic(user, password))
            .ok_or_else(|| "A Bitbucket app password needs your username, not your email.".to_string()),
        (None, None) => Err("Add a Bitbucket API token or app password.".to_string()),
    }
}

/// The configured workspace, else the username's own; `None` if neither is a valid slug.
pub fn bitbucket_workspace(cfg: &BTreeMap<String, String>) -> Option<&str> {
    setting(cfg, "workspace")
        .or_else(|| setting(cfg, "username"))
        .filter(|slug| slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
}

async fn probe_bitbucket(cfg: &BTreeMap<String, String>) -> Result<String, String> {
    let authorization = bitbucket_authorization(cfg)?;
    let mut status = status_of(&format!("{BITBUCKET_API}/user"), &authorization).await?;
    // Access tokens have no user to look up, and a repository-scoped API token may not read it.
    if let Some(workspace) = bitbucket_workspace(cfg)
        && matches!(status, 401 | 403)
    {
        status = status_of(
            &format!("{BITBUCKET_API}/repositories/{workspace}?pagelen=1"),
            &authorization,
        )
        .await?;
    }

    verdict("bitbucket", status)
}

/// Calls an endpoint that only answers to valid credentials.
pub async fn probe_provider(kind: &str, url: Option<&str>, cfg: &BTreeMap<String, String>) -> Result<String, String> {
    let (path, scheme) = match kind {
        "github" => return probe_github(url, cfg).await,
        "bitbucket" => return probe_bitbucket(cfg).await,
        "gitlab" => ("/api/v4/user", "Bearer"),
        "gitea" => ("/api/v1/user", "token"),
        _ => return Err(format!("Unsupported provider type: {kind}")),
    };
    let token = setting(cfg, "access_token").ok_or("Add an access token or authorize with OAuth.")?;
    let base = api_url(kind, url, cfg);

    verdict(
        kind,
        status_of(&format!("{base}{path}"), &format!("{scheme} {token}")).await?,
    )
}

pub async fn exchange_github_manifest(gh_base: &str, code: &str) -> Result<GithubManifestConversion, String> {
    let api_url = format!("{}/app-manifests/{code}/conversions", github_api_base(Some(gh_base))?);

    let res = client::post(&api_url)
        .timeout(Duration::from_secs(15))
        .header("User-Agent", "openoxide-laravel")
        .header("Accept", "application/vnd.github+json")
        .await
        .map_err(|e| format!("GitHub manifest exchange failed: {e}"))?;

    if !res.successful() {
        return Err(format!(
            "GitHub manifest exchange returned HTTP {}.",
            res.status().as_u16()
        ));
    }

    res.json()
        .map_err(|e| format!("Failed to parse GitHub manifest response: {e}"))
}
