//! OAuth sign-in for GitLab and Gitea, and keeping the resulting tokens fresh.

use std::collections::BTreeMap;
use std::time::Duration;

use laravel::cache;
use laravel::http::client;
use laravel::model::update;
use laravel::prelude::*;
use serde::Deserialize;

use crate::models::GitProvider;
use crate::services::git::{api_url, base_url, setting};

/// Refreshed this many seconds early, so a token does not expire mid-clone.
const EXPIRY_MARGIN: i64 = 120;

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
}

pub fn supports_oauth(kind: &str) -> bool {
    matches!(kind, "gitlab" | "gitea")
}

fn client_credentials(config: &BTreeMap<String, String>) -> Result<(&str, &str), String> {
    setting(config, "client_id")
        .zip(setting(config, "client_secret"))
        .ok_or_else(|| "Save a client ID and client secret first.".to_string())
}

/// Where the browser signs in: the public URL, never the internal one.
pub fn authorization_url(provider: &GitProvider, redirect_uri: &str, state: &str) -> Result<String, String> {
    let kind = provider.provider_type.as_str();
    let (path, scope) = match kind {
        "gitlab" => ("/oauth/authorize", "read_user read_api read_repository"),
        "gitea" => ("/login/oauth/authorize", "read:user read:repository read:organization"),
        _ => return Err("OAuth sign-in is only available for GitLab and Gitea.".to_string()),
    };
    let (client_id, _) = client_credentials(&provider.config_json)?;
    let base = base_url(kind, provider.url.as_deref()).unwrap_or_default();

    Ok(format!(
        "{base}{path}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}",
        urlencoding::encode(client_id),
        urlencoding::encode(redirect_uri),
        urlencoding::encode(scope),
        urlencoding::encode(state),
    ))
}

async fn request_token(provider: &GitProvider, grant: &[(&str, &str)]) -> Result<TokenResponse, String> {
    let path = match provider.provider_type.as_str() {
        "gitlab" => "/oauth/token",
        "gitea" => "/login/oauth/access_token",
        _ => return Err("OAuth sign-in is only available for GitLab and Gitea.".to_string()),
    };
    let (client_id, client_secret) = client_credentials(&provider.config_json)?;
    let base = api_url(&provider.provider_type, provider.url.as_deref(), &provider.config_json);
    let mut form = vec![("client_id", client_id), ("client_secret", client_secret)];
    form.extend_from_slice(grant);

    let response = client::post(format!("{base}{path}"))
        .timeout(Duration::from_secs(15))
        .header("User-Agent", "openoxide-laravel")
        .header("Accept", "application/json")
        .form(form)
        .await
        .map_err(|error| format!("Could not reach the provider: {error}"))?;
    if !response.successful() {
        return Err(format!(
            "The provider refused the token request (HTTP {}).",
            response.status().as_u16()
        ));
    }

    response
        .json()
        .map_err(|_| "The provider sent an unexpected token response.".to_string())
}

fn store_tokens(config: &mut BTreeMap<String, String>, tokens: TokenResponse) {
    config.insert("access_token".to_string(), tokens.access_token);
    if let Some(refresh) = tokens.refresh_token {
        config.insert("refresh_token".to_string(), refresh);
    }
    match tokens.expires_in {
        Some(seconds) => {
            let expires_at = laravel::now().timestamp().as_second() + seconds;
            config.insert("expires_at".to_string(), expires_at.to_string());
        }
        None => {
            config.remove("expires_at");
        }
    }
}

async fn save(provider: &mut GitProvider, config: BTreeMap<String, String>) -> laravel::Result<()> {
    update!(provider {
        config_json: &config,
        configured: true,
    })
    .await?;

    Ok(())
}

pub async fn exchange_code(provider: &mut GitProvider, code: &str, redirect_uri: &str) -> Result<(), String> {
    let tokens = request_token(
        provider,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri),
        ],
    )
    .await?;
    let mut config = (*provider.config_json).clone();
    config.insert("redirect_uri".to_string(), redirect_uri.to_string());
    store_tokens(&mut config, tokens);

    save(provider, config)
        .await
        .map_err(|error| format!("Could not save the tokens: {error}"))
}

fn expires_soon(config: &BTreeMap<String, String>) -> bool {
    setting(config, "expires_at")
        .and_then(|at| at.parse::<i64>().ok())
        .is_some_and(|at| at - EXPIRY_MARGIN <= laravel::now().timestamp().as_second())
}

async fn refresh_now(provider: &mut GitProvider) -> Result<(), String> {
    let config = &*provider.config_json;
    let refresh = setting(config, "refresh_token")
        .ok_or("Authorize the provider again: there is no refresh token.")?
        .to_string();
    let redirect_uri = setting(config, "redirect_uri").map(str::to_string);
    let mut grant = vec![("grant_type", "refresh_token"), ("refresh_token", refresh.as_str())];
    if let Some(redirect_uri) = &redirect_uri {
        grant.push(("redirect_uri", redirect_uri));
    }
    let tokens = request_token(provider, &grant).await?;
    let mut config = (*provider.config_json).clone();
    store_tokens(&mut config, tokens);

    save(provider, config)
        .await
        .map_err(|error| format!("Could not save the tokens: {error}"))
}

/// Refreshes under a lock: GitLab accepts each refresh token only once.
async fn refresh_locked(provider: &mut GitProvider, force: bool) -> Result<(), String> {
    let id = provider.id;
    let outcome = async {
        cache::lock(&format!("git-oauth:{id}"), 30.seconds())?
            .block(20.seconds())
            .get(async || {
                let mut current = GitProvider::find_or_fail(id).await?;
                let refreshed = if force || expires_soon(&current.config_json) {
                    refresh_now(&mut current).await
                } else {
                    Ok(())
                };
                Ok::<_, laravel::Error>(refreshed.map(|()| current))
            })
            .await
    }
    .await;
    *provider = outcome.map_err(|error| format!("Could not refresh the token: {error}"))??;

    Ok(())
}

pub async fn refresh(provider: &mut GitProvider) -> Result<(), String> {
    refresh_locked(provider, true).await
}

/// Replaces an OAuth access token that is about to expire; anything else is left as it is.
pub async fn ensure_fresh(provider: &mut GitProvider) -> Result<(), String> {
    if !supports_oauth(&provider.provider_type)
        || setting(&provider.config_json, "refresh_token").is_none()
        || !expires_soon(&provider.config_json)
    {
        return Ok(());
    }

    refresh_locked(provider, false).await
}
