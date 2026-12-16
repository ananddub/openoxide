//! Credentials for cloning a service's repository, from its Git provider.

use std::collections::BTreeMap;

use base64::Engine as _;

use super::plan::{ComposeSource, DeployPlan};
use crate::models::{GitProvider, Project, Service, SshKey};
use crate::services::git::{self, setting};
use crate::services::git_oauth;

#[derive(Debug, PartialEq, Eq)]
pub enum RepositoryAuth {
    /// `token` is `user:secret`, sent as HTTP Basic to `url`.
    Token {
        url: String,
        token: String,
    },
    SshKey {
        provider_id: u64,
        key: String,
    },
    /// The key chosen on the service itself, for a Git URL with no provider.
    ServiceKey {
        key_id: u64,
        key: String,
    },
}

impl RepositoryAuth {
    /// Everything of this that must never reach a deployment log.
    pub fn secrets(&self) -> Vec<String> {
        let Self::Token { token, .. } = self else {
            return Vec::new();
        };
        let secret = token.split_once(':').map_or(token.as_str(), |(_, secret)| secret);
        vec![
            secret.to_string(),
            base64::engine::general_purpose::STANDARD.encode(token),
        ]
    }
}

/// The host and path of an HTTPS, `ssh://` or `git@host:path` remote.
fn remote_parts(url: &str) -> Option<(String, &str)> {
    let (authority, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        None => url.split_once(':')?,
    };
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    Some((host.to_ascii_lowercase(), path.trim_start_matches('/')))
}

/// One address of a provider; `prefix` is the path it is installed under.
struct Origin {
    scheme: String,
    host: String,
    prefix: String,
}

impl Origin {
    fn parse(kind: &str, url: Option<&str>) -> Option<Self> {
        let url = git::base_url(kind, url)?;
        let (scheme, rest) = url.split_once("://")?;
        let (host, prefix) = rest.split_once('/').unwrap_or((rest, ""));
        Some(Self {
            scheme: scheme.to_ascii_lowercase(),
            host: host.to_ascii_lowercase(),
            prefix: if prefix.is_empty() {
                String::new()
            } else {
                format!("{prefix}/")
            },
        })
    }

    fn public(provider: &GitProvider) -> Option<Self> {
        Self::parse(&provider.provider_type, provider.url.as_deref())
    }

    fn internal(provider: &GitProvider) -> Option<Self> {
        let url = git::internal_url(&provider.provider_type, &provider.config_json)?;
        Self::parse(&provider.provider_type, Some(url))
    }

    /// The repository at `path` on `from`, as this address spells it.
    fn url_for(&self, from: &Self, path: &str) -> String {
        let repository = path.strip_prefix(&from.prefix).unwrap_or(path);
        format!("{}://{}/{}{repository}", self.scheme, self.host, self.prefix)
    }
}

/// `repo_url` as the provider's other address (public or internal) spells it.
pub fn repository_aliases(provider: &GitProvider, repo_url: &str) -> Vec<String> {
    let (Some((host, path)), Some(public), Some(internal)) = (
        remote_parts(repo_url),
        Origin::public(provider),
        Origin::internal(provider),
    ) else {
        return Vec::new();
    };

    [(&public, &internal), (&internal, &public)]
        .into_iter()
        .filter(|(from, _)| from.host == host)
        .map(|(from, to)| to.url_for(from, path))
        .collect()
}

fn is_ssh(repo_url: &str) -> bool {
    !repo_url.starts_with("http://") && !repo_url.starts_with("https://")
}

/// The provider's linked SSH key comes first, then its stored settings, then its GitHub App.
pub async fn clone_auth(provider: &GitProvider, repo_url: &str) -> Result<Option<RepositoryAuth>, String> {
    if is_ssh(repo_url)
        && let Some(key_id) = provider.ssh_key_id
    {
        let key = SshKey::query()
            .filter(SshKey::id.eq(key_id) & SshKey::user_id.eq(provider.user_id) & SshKey::is_local.is_null())
            .first()
            .await
            .map_err(|error| format!("Could not load the Git provider's SSH key: {error}"))?
            .ok_or("The Git provider's SSH key is not available.")?;

        return Ok(Some(RepositoryAuth::SshKey {
            provider_id: provider.id,
            key: (*key.private_key_encrypted).clone(),
        }));
    }

    match repository_auth(provider, repo_url) {
        Some(auth) => Ok(Some(auth)),
        None => app_auth(provider, repo_url).await,
    }
}

/// What the provider's stored settings offer for `repo_url`; `None` leaves the clone anonymous.
/// Credentials are only ever offered to the provider's own addresses, and an internal URL, when
/// set, is the one fetched.
pub fn repository_auth(provider: &GitProvider, repo_url: &str) -> Option<RepositoryAuth> {
    let config = &*provider.config_json;
    if is_ssh(repo_url)
        && let Some(key) = setting(config, "ssh_private_key")
    {
        return Some(RepositoryAuth::SshKey {
            provider_id: provider.id,
            key: key.to_string(),
        });
    }

    let (host, path) = remote_parts(repo_url)?;
    let public = Origin::public(provider)?;
    let internal = Origin::internal(provider);
    let matching: Vec<&Origin> = [Some(&public), internal.as_ref()]
        .into_iter()
        .flatten()
        .filter(|origin| origin.host == host)
        .collect();
    let from = *matching.first()?;
    // Plain HTTP only for a self-hosted server that was configured that way.
    let plain = matches!(provider.provider_type.as_str(), "gitlab" | "gitea")
        && matching.iter().any(|origin| origin.scheme == "http");
    if repo_url.starts_with("http://") && !plain {
        return None;
    }
    let url = match &internal {
        Some(internal) => internal.url_for(from, path),
        None if plain && !repo_url.starts_with("https://") => format!("http://{host}/{path}"),
        None => format!("https://{host}/{path}"),
    };
    let token = match provider.provider_type.as_str() {
        "github" => format!("x-access-token:{}", setting(config, "access_token")?),
        "bitbucket" => bitbucket_token(config)?,
        _ => format!("oauth2:{}", setting(config, "access_token")?),
    };

    Some(RepositoryAuth::Token { url, token })
}

fn bitbucket_token(config: &BTreeMap<String, String>) -> Option<String> {
    let username = setting(config, "username");
    let email = setting(config, "email");
    if let Some(token) = setting(config, "api_token") {
        let user = match email.or(username) {
            // Atlassian API tokens sign in to the API with an email, which Git does not accept.
            Some(user) if user.contains('@') => "x-bitbucket-api-token-auth",
            Some(user) => user,
            None => "x-token-auth",
        };
        return Some(format!("{user}:{token}"));
    }
    Some(format!(
        "{}:{}",
        git::app_password_username(config)?,
        setting(config, "app_password")?
    ))
}

/// A short-lived installation token for providers connected as a GitHub App.
pub async fn app_auth(provider: &GitProvider, repo_url: &str) -> Result<Option<RepositoryAuth>, String> {
    let config = &*provider.config_json;
    if provider.provider_type != "github"
        || setting(config, "app_id").is_none()
        || setting(config, "private_key").is_none()
    {
        return Ok(None);
    }
    let Some((host, path)) = remote_parts(repo_url) else {
        return Ok(None);
    };
    if Origin::public(provider).is_none_or(|origin| host != origin.host) {
        return Ok(None);
    }
    let failed = |error: String| format!("GitHub App authentication failed: {error}");

    let api = git::github_api_base(provider.url.as_deref()).map_err(failed)?;
    let jwt = git::github_app_jwt(config).map_err(failed)?;
    let installation = match git::configured_installation(config).map_err(failed)? {
        Some(id) => id,
        None => {
            let repository = path.trim_end_matches('/').trim_end_matches(".git");
            git::github_repository_installation(&api, &jwt, repository)
                .await
                .map_err(failed)?
        }
    };
    let token = git::github_installation_token(&api, &jwt, installation)
        .await
        .map_err(failed)?;

    Ok(Some(RepositoryAuth::Token {
        url: format!("https://{host}/{path}"),
        token: format!("x-access-token:{token}"),
    }))
}

pub(crate) async fn resolve_auth(service: &Service, plan: &DeployPlan) -> Result<Option<RepositoryAuth>, String> {
    let repo_url = match plan {
        DeployPlan::App { drop: Some(_), .. } => return Ok(None),
        DeployPlan::App { repo_url, .. } => repo_url,
        DeployPlan::Compose(compose) => match &compose.source {
            ComposeSource::Git { repo_url, .. } => repo_url,
            ComposeSource::Raw { .. } => return Ok(None),
        },
        DeployPlan::Image { .. } | DeployPlan::Database { .. } | DeployPlan::Release { .. } => return Ok(None),
    };
    if is_ssh(repo_url)
        && let Some(key_id) = service.ssh_key_id
    {
        let project = Project::find_or_fail(service.project_id)
            .await
            .map_err(|error| format!("Could not load the project: {error}"))?;
        let key = SshKey::query()
            .filter(SshKey::id.eq(key_id) & SshKey::user_id.eq(project.user_id) & SshKey::is_local.is_null())
            .first()
            .await
            .map_err(|error| format!("Could not load the service's SSH key: {error}"))?
            .ok_or("The service's SSH key is not available.")?;

        return Ok(Some(RepositoryAuth::ServiceKey {
            key_id,
            key: (*key.private_key_encrypted).clone(),
        }));
    }
    let Some(provider_id) = service.git_provider_id else {
        return Ok(None);
    };
    let load = async {
        let project = Project::find_or_fail(service.project_id).await?;
        GitProvider::query()
            .filter(GitProvider::id.eq(provider_id) & GitProvider::user_id.eq(project.user_id))
            .first()
            .await
    };
    let Some(mut provider) = load
        .await
        .map_err(|error| format!("Could not load the Git provider: {error}"))?
    else {
        return Err("The service's Git provider no longer exists.".to_string());
    };

    git_oauth::ensure_fresh(&mut provider).await?;

    clone_auth(&provider, repo_url).await
}
