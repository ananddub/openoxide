use std::collections::BTreeMap;

use laravel::auth::Authenticated;
use laravel::http::{Json, Query};
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::url;
use serde::Serialize;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::git_providers::{
    GitProviderView, GithubManifestCallbackQuery, SaveGitProvider, SshKeyOption, TestGitProviderInput,
    UpdateGitProvider,
};
use crate::http::handlers::{git_provider_oauth, servers};
use crate::models::{GitProvider, GitProviderPolicy, Service, SshKey, User, Workspace};
use crate::services::git::{self, is_github_base_url};
use crate::services::git_listing::{self, Repository};
use crate::services::git_oauth;

const SECRET_KEYS: &[&str] = &[
    "client_secret",
    "private_key",
    "secret",
    "access_token",
    "refresh_token",
    "app_password",
    "api_token",
    "webhook_secret",
    "ssh_private_key",
];

fn parse_config_map(raw: &str) -> BTreeMap<String, String> {
    serde_json::from_str::<BTreeMap<String, String>>(raw).unwrap_or_default()
}

fn is_configured(kind: &str, cfg: &BTreeMap<String, String>) -> bool {
    let has = |k: &str| cfg.get(k).is_some_and(|v| !v.trim().is_empty());
    match kind {
        "github" => has("access_token") || (has("app_id") && has("private_key")),
        "gitlab" | "gitea" => has("access_token"),
        "bitbucket" => has("api_token") || (git::app_password_username(cfg).is_some() && has("app_password")),
        _ => false,
    }
}

pub(crate) fn to_view(p: GitProvider) -> GitProviderView {
    let get = |k: &str| p.config_json.get(k).filter(|v| !v.trim().is_empty()).cloned();
    let stored_secrets = SECRET_KEYS.iter().copied().filter(|key| get(key).is_some()).collect();
    let install_url = get("app_slug").and_then(|slug| github_install_url(p.url.as_deref(), &slug));
    GitProviderView {
        stored_secrets,
        email: get("email"),
        internal_url: get("internal_url"),
        group_name: get("group_name"),
        id: p.id,
        name: p.name,
        provider_type: p.provider_type,
        url: p.url,
        ssh_key_id: p.ssh_key_id,
        configured: p.configured,
        last_test_status: p.last_test_status,
        app_name: get("app_name"),
        app_id: get("app_id"),
        installation_id: get("installation_id"),
        install_url,
        client_id: get("client_id"),
        account_login: get("account_login"),
        account_avatar_url: get("account_avatar_url"),
        account_url: get("account_url"),
        account_type: get("account_type"),
        username: get("username"),
        workspace: get("workspace"),
        created_at: p.created_at,
        updated_at: p.updated_at,
    }
}

fn github_install_url(url: Option<&str>, slug: &str) -> Option<String> {
    let base = git::base_url("github", url)?;
    Some(format!("{base}/apps/{}/installations/new", urlencoding::encode(slug)))
}

async fn audit(user: &User, action: &str, name: &str) {
    AuditRecorded::emit(user, action, "infrastructure", "git_provider", Some(name), None).await;
}

const MANIFEST_STATE: &str = "github_manifest_state";

pub async fn index(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    // Reused across visits so a second tab doesn't invalidate a flow already on GitHub...
    let state = session.get::<String>(MANIFEST_STATE).unwrap_or_else(|| {
        let state = uuid::Uuid::new_v4().simple().to_string();
        session.put(MANIFEST_STATE, &state);
        state
    });

    let providers = GitProvider::query()
        .filter(crate::in_workspace!(GitProvider, scope))
        .order_by(GitProvider::id.desc())
        .get()
        .await?;

    let views: Vec<GitProviderView> = providers.into_iter().map(to_view).collect();

    let ssh_keys: Vec<SshKeyOption> = SshKey::query()
        .filter(crate::in_workspace!(SshKey, scope) & SshKey::is_local.is_null())
        .order_by(SshKey::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|key| SshKeyOption {
            key_type: key.public_key.split_whitespace().next().map(str::to_string),
            id: key.id,
            name: key.name,
            fingerprint: key.fingerprint,
        })
        .collect();

    Ok(inertia::render(
        "GitProviders",
        props! {
            providers => views,
            sshKeys => ssh_keys,
            manifestState => state,
            oauthRedirectUri => url::to(git_provider_oauth::CALLBACK_PATH),
            webhookBaseUrl => url::to("/webhooks"),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveGitProvider>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let provider_type = form.provider_type.as_deref().unwrap_or("github").to_ascii_lowercase();
    let mut name = match form.name.as_deref().map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => name.to_string(),
        None => default_name(user.id, &provider_type).await?,
    };
    let mut cfg = parse_config_map(form.config_json.as_deref().unwrap_or("{}"));
    let configured = is_configured(&provider_type, &cfg);
    if let Some(key_id) = form.ssh_key_id {
        servers::selectable_key(&user, key_id).await?;
    }

    if provider_type == "github" && cfg.get("access_token").is_some_and(|token| !token.trim().is_empty()) {
        if let Some(login) = fetch_github_account(form.url.as_deref(), &mut cfg).await {
            name = available_name(user.id, 0, &login, &name).await?;
        }
    }

    create!(GitProvider {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        name: &name,
        provider_type: &provider_type,
        url: form.url.as_deref(),
        ssh_key_id: form.ssh_key_id,
        config_json: &cfg,
        configured: configured,
    })
    .await?;

    audit(&user, "git_provider.created", &name).await;

    Ok(redirect!(index).with("status", "Git provider added."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut git_provider: GitProvider,
    Valid(form): Valid<UpdateGitProvider>,
) -> laravel::Result<Redirect> {
    user.authorize(GitProviderPolicy::update, &git_provider).await?;

    let name = form
        .name
        .present()
        .cloned()
        .unwrap_or_else(|| git_provider.name.clone());
    let url = match form.url.present() {
        Some(sent) => sent.clone(),
        None => git_provider.url.clone(),
    };
    let provider_type = form
        .provider_type
        .as_deref()
        .unwrap_or(&git_provider.provider_type)
        .to_ascii_lowercase();

    let mut existing = (*git_provider.config_json).clone();
    let incoming = parse_config_map(form.config_json.as_deref().unwrap_or("{}"));

    // A token typed in by hand replaces the OAuth grant, which would otherwise refresh over it.
    if incoming
        .get("access_token")
        .is_some_and(|token| !token.trim().is_empty())
    {
        existing.remove("refresh_token");
        existing.remove("expires_at");
    }

    for (k, v) in incoming {
        if SECRET_KEYS.contains(&k.as_str()) && v.trim().is_empty() {
            continue;
        }
        existing.insert(k, v);
    }

    let ssh_key_id = match form.ssh_key_id.present() {
        Some(sent) => {
            if let Some(key_id) = *sent {
                servers::selectable_key(&user, key_id).await?;
            }
            existing.remove("ssh_private_key");
            *sent
        }
        None => git_provider.ssh_key_id,
    };

    let configured = is_configured(&provider_type, &existing);

    update!(git_provider {
        name: &name,
        provider_type: &provider_type,
        url: url.as_deref(),
        ssh_key_id: ssh_key_id,
        config_json: &existing,
        configured: configured,
        last_test_status: None::<String>,
        last_tested_at: None::<laravel::time::Timestamp>,
    })
    .await?;

    audit(&user, "git_provider.updated", &name).await;

    Ok(redirect!(index).with("status", "Git provider updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, git_provider: GitProvider) -> laravel::Result<Redirect> {
    user.authorize(GitProviderPolicy::delete, &git_provider).await?;
    let services = Service::query()
        .filter(Service::git_provider_id.eq(Some(git_provider.id)))
        .count()
        .await?;
    if services > 0 {
        let message = format!("Delete failed: {services} service(s) still use this Git provider.");
        return Ok(redirect!(index).with("status", message));
    }
    let name = git_provider.name.clone();
    git_provider.delete().await?;

    audit(&user, "git_provider.deleted", &name).await;

    Ok(redirect!(index).with("status", "Git provider deleted."))
}

pub async fn github_manifest_callback(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Query(query): Query<GithubManifestCallbackQuery>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let expected = session.pull::<String>(MANIFEST_STATE);
    if expected.is_none() || expected != query.state {
        return Ok(redirect!(index).with("status", "GitHub setup link expired or is invalid. Start again."));
    }

    let is_code = |code: &&str| code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let Some(code) = query.code.as_deref().filter(is_code) else {
        return Ok(redirect!(index).with("status", "Missing GitHub manifest code."));
    };

    let gh_base = query
        .gh
        .as_deref()
        .unwrap_or("https://github.com")
        .trim_end_matches('/');
    if !is_github_base_url(gh_base) {
        return Ok(redirect!(index).with("status", "Invalid GitHub base URL."));
    }

    let conv = match git::exchange_github_manifest(gh_base, code).await {
        Ok(c) => c,
        Err(msg) => {
            return Ok(redirect!(index).with("status", msg));
        }
    };

    let app_name = conv
        .name
        .or_else(|| conv.slug.clone())
        .unwrap_or_else(|| format!("github-app-{}", conv.id));
    // The code is spent, so a taken name must not lose the App's credentials.
    let taken = GitProvider::query()
        .filter(crate::in_workspace!(GitProvider, scope) & GitProvider::name.eq(app_name.as_str()))
        .exists()
        .await?;
    let mut name = if taken {
        format!("{app_name} ({})", conv.id)
    } else {
        app_name.clone()
    };

    let mut cfg = BTreeMap::new();
    if let Some(login) = conv.owner.and_then(|owner| store_account(owner, &mut cfg)) {
        name = available_name(user.id, 0, &login, &name).await?;
    }
    cfg.insert("app_name".to_string(), app_name.clone());
    cfg.insert("app_id".to_string(), conv.id.to_string());
    if let Some(slug) = &conv.slug {
        cfg.insert("app_slug".to_string(), slug.clone());
    }
    if let Some(cid) = conv.client_id {
        cfg.insert("client_id".to_string(), cid);
    }
    if let Some(cs) = conv.client_secret {
        cfg.insert("client_secret".to_string(), cs);
    }
    if let Some(pem) = conv.pem {
        cfg.insert("private_key".to_string(), pem);
    }
    if let Some(ws) = conv.webhook_secret {
        cfg.insert("secret".to_string(), ws);
    }

    create!(GitProvider {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        name: &name,
        provider_type: "github",
        url: Some(gh_base.to_string()),
        config_json: &cfg,
        configured: true,
    })
    .await?;

    audit(&user, "git_provider.created", &name).await;

    // A new App can reach no repository until it is installed.
    let install = conv.slug.and_then(|slug| github_install_url(Some(gh_base), &slug));
    let redirect = install.map_or_else(|| redirect!(index), Redirect::to);

    Ok(redirect.with("status", "GitHub App created. Install it to give it repositories."))
}

/// Stores the GitHub profile on `config` and returns its login.
async fn fetch_github_account(url: Option<&str>, config: &mut BTreeMap<String, String>) -> Option<String> {
    let account = git::github_account(url, config).await.ok()?;
    store_account(account, config)
}

fn store_account(account: git::GithubAccount, config: &mut BTreeMap<String, String>) -> Option<String> {
    let login = account.login.trim().to_string();
    if login.is_empty() {
        return None;
    }
    config.insert("account_login".into(), login.clone());
    for (key, value) in [
        ("account_avatar_url", account.avatar_url),
        ("account_url", account.html_url),
        ("account_type", account.kind),
    ] {
        match value {
            Some(value) => config.insert(key.into(), value),
            None => config.remove(key),
        };
    }
    Some(login)
}

/// The provider label, numbered when the user already has one with that name.
async fn default_name(user_id: u64, provider_type: &str) -> laravel::Result<String> {
    let label = match provider_type {
        "github" => "GitHub",
        "gitlab" => "GitLab",
        "bitbucket" => "Bitbucket",
        "gitea" => "Gitea",
        _ => "Git",
    };
    let mut name = label.to_string();
    let mut n = 1;
    while GitProvider::query()
        .filter(GitProvider::user_id.eq(user_id) & GitProvider::name.eq(name.as_str()))
        .exists()
        .await?
    {
        n += 1;
        name = format!("{label} {n}");
    }
    Ok(name)
}

/// `login`, unless another provider of the user already has that name.
async fn available_name(user_id: u64, provider_id: u64, login: &str, current: &str) -> laravel::Result<String> {
    let taken = GitProvider::query()
        .filter(GitProvider::user_id.eq(user_id) & GitProvider::name.eq(login) & GitProvider::id.ne(provider_id))
        .exists()
        .await?;
    Ok(if taken { current.to_string() } else { login.to_string() })
}

pub async fn test_raw(
    Authenticated(_user): Authenticated<User>,
    Valid(form): Valid<TestGitProviderInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let provider_type = form.provider_type.as_deref().unwrap_or("github").to_ascii_lowercase();
    let cfg = parse_config_map(form.config_json.as_deref().unwrap_or("{}"));

    let outcome = git::probe_provider(&provider_type, form.url.as_deref(), &cfg).await;

    Ok(Json(outcome.into()))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut git_provider: GitProvider,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(GitProviderPolicy::update, &git_provider).await?;

    let outcome = match git_oauth::ensure_fresh(&mut git_provider).await {
        Ok(()) => {
            git::probe_provider(
                &git_provider.provider_type,
                git_provider.url.as_deref(),
                &git_provider.config_json,
            )
            .await
        }
        Err(error) => Err(error),
    };
    let result = ConnectionTest::from(outcome);
    let mut config = (*git_provider.config_json).clone();
    let mut name = git_provider.name.clone();
    if git_provider.provider_type == "github" && result.status() == "succeeded" {
        let first_fetch = config.get("account_login").is_none_or(|login| login.trim().is_empty());
        if let Some(login) = fetch_github_account(git_provider.url.as_deref(), &mut config).await {
            if first_fetch {
                name = available_name(git_provider.user_id, git_provider.id, &login, &name).await?;
            }
        }
    }
    update!(git_provider {
        name: &name,
        config_json: &config,
        last_test_status: Some(result.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(result))
}

/// `error` explains an empty list, so the form can fall back to typing.
#[derive(Serialize)]
pub struct Listing<T> {
    items: Vec<T>,
    error: Option<String>,
}

impl<T> From<Result<Vec<T>, String>> for Listing<T> {
    fn from(result: Result<Vec<T>, String>) -> Self {
        match result {
            Ok(items) => Self { items, error: None },
            Err(error) => Self {
                items: Vec::new(),
                error: Some(error),
            },
        }
    }
}

#[laravel::query]
pub struct BranchesQuery {
    pub repo: Option<String>,
}

pub async fn repos(
    Authenticated(user): Authenticated<User>,
    mut git_provider: GitProvider,
) -> laravel::Result<Json<Listing<Repository>>> {
    user.authorize(GitProviderPolicy::view, &git_provider).await?;

    let result = match git_oauth::ensure_fresh(&mut git_provider).await {
        Ok(()) => git_listing::repositories(&git_provider).await,
        Err(error) => Err(error),
    };

    Ok(Json(result.into()))
}

pub async fn branches(
    Authenticated(user): Authenticated<User>,
    mut git_provider: GitProvider,
    Query(query): Query<BranchesQuery>,
) -> laravel::Result<Json<Listing<String>>> {
    user.authorize(GitProviderPolicy::view, &git_provider).await?;

    let repo = query
        .repo
        .as_deref()
        .filter(|repo| git_listing::is_repo_name(&git_provider.provider_type, repo));
    let result = match repo {
        Some(repo) => match git_oauth::ensure_fresh(&mut git_provider).await {
            Ok(()) => git_listing::branches(&git_provider, repo).await,
            Err(error) => Err(error),
        },
        None => Err("Pick a repository as owner/name.".to_string()),
    };

    Ok(Json(result.into()))
}
