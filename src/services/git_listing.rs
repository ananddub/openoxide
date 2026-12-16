//! The repositories and branches a Git provider's credentials can see.

use std::collections::HashSet;
use std::time::Duration;

use laravel::http::client::{self, PendingRequest, Response};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::models::GitProvider;
use crate::services::git::{self, BITBUCKET_API, api_url, github_json, setting};

/// A picker holds at most this many pages; anything past that is typed by hand.
const MAX_PAGES: u32 = 10;

#[derive(Serialize)]
pub struct Repository {
    pub full_name: String,
    pub clone_url: String,
    pub default_branch: String,
    pub private: bool,
    /// The owner's or organization's avatar.
    pub avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct Avatar {
    avatar_url: Option<String>,
}

#[derive(Deserialize)]
struct GithubRepository {
    full_name: String,
    clone_url: String,
    default_branch: String,
    private: bool,
    owner: Option<Avatar>,
}

impl From<GithubRepository> for Repository {
    fn from(repo: GithubRepository) -> Self {
        Self {
            full_name: repo.full_name,
            clone_url: repo.clone_url,
            default_branch: repo.default_branch,
            private: repo.private,
            avatar_url: repo.owner.and_then(|owner| owner.avatar_url),
        }
    }
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Deserialize)]
struct InstallationRepositories {
    repositories: Vec<GithubRepository>,
}

#[derive(Deserialize)]
struct Installation {
    id: u64,
}

#[derive(Deserialize)]
struct GitlabProject {
    path_with_namespace: String,
    http_url_to_repo: String,
    default_branch: Option<String>,
    visibility: Option<String>,
    avatar_url: Option<String>,
    namespace: Option<Avatar>,
    owner: Option<Avatar>,
}

#[derive(Deserialize)]
struct GiteaRepository {
    full_name: String,
    clone_url: String,
    default_branch: Option<String>,
    private: bool,
    owner: Option<Avatar>,
}

#[derive(Deserialize)]
struct BitbucketPage<T> {
    values: Vec<T>,
    next: Option<String>,
}

#[derive(Deserialize)]
struct BitbucketRepository {
    full_name: String,
    is_private: bool,
    mainbranch: Option<Named>,
    links: BitbucketLinks,
    workspace: Option<BitbucketOwner>,
    owner: Option<BitbucketOwner>,
}

#[derive(Deserialize)]
struct BitbucketOwner {
    links: Option<BitbucketOwnerLinks>,
}

#[derive(Deserialize)]
struct BitbucketOwnerLinks {
    avatar: Option<BitbucketAvatar>,
}

#[derive(Deserialize)]
struct BitbucketAvatar {
    href: String,
}

#[derive(Deserialize)]
struct BitbucketLinks {
    clone: Vec<BitbucketLink>,
}

#[derive(Deserialize)]
struct BitbucketLink {
    name: String,
    href: String,
}

/// `owner/name`, or for GitLab a project nested in subgroups.
pub fn is_repo_name(kind: &str, repo: &str) -> bool {
    let is_segment =
        |s: &str| !matches!(s, "" | "." | "..") && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    let segments: Vec<&str> = repo.split('/').collect();

    (segments.len() == 2 || (kind == "gitlab" && segments.len() > 2)) && segments.into_iter().all(is_segment)
}

pub async fn repositories(provider: &GitProvider) -> Result<Vec<Repository>, String> {
    match provider.provider_type.as_str() {
        "github" => github_repositories(provider).await,
        "gitlab" => gitlab_repositories(provider).await,
        "gitea" => gitea_repositories(provider).await,
        "bitbucket" => bitbucket_repositories(provider).await,
        kind => Err(format!("Unsupported provider type: {kind}")),
    }
}

pub async fn branches(provider: &GitProvider, repo: &str) -> Result<Vec<String>, String> {
    let named = match provider.provider_type.as_str() {
        "github" => github_branches(provider, repo).await?,
        "gitlab" => {
            let url = format!(
                "{}/api/v4/projects/{}/repository/branches",
                self_hosted_api(provider),
                urlencoding::encode(repo)
            );
            let authorization = token_authorization(provider, "Bearer")?;
            linked_pages(&url, "per_page", 100, &authorization).await?
        }
        "gitea" => {
            let url = format!("{}/api/v1/repos/{repo}/branches", self_hosted_api(provider));
            let authorization = token_authorization(provider, "token")?;
            linked_pages(&url, "limit", 50, &authorization).await?
        }
        "bitbucket" => {
            let url = format!("{BITBUCKET_API}/repositories/{repo}/refs/branches?pagelen=100");
            bitbucket_pages::<Named>(url, &git::bitbucket_authorization(&provider.config_json)?).await?
        }
        kind => return Err(format!("Unsupported provider type: {kind}")),
    };

    Ok(named.into_iter().map(|branch| branch.name).collect())
}

fn self_hosted_api(provider: &GitProvider) -> String {
    api_url(&provider.provider_type, provider.url.as_deref(), &provider.config_json)
}

fn token_authorization(provider: &GitProvider, scheme: &str) -> Result<String, String> {
    let token =
        setting(&provider.config_json, "access_token").ok_or("Add an access token or authorize the provider first.")?;

    Ok(format!("{scheme} {token}"))
}

async fn send<T: DeserializeOwned>(request: PendingRequest, authorization: &str) -> Result<T, String> {
    decode(&fetch(request, authorization).await?)
}

fn decode<T: DeserializeOwned>(response: &Response) -> Result<T, String> {
    response
        .json()
        .map_err(|e| format!("Unexpected provider response: {e}"))
}

async fn fetch(request: PendingRequest, authorization: &str) -> Result<Response, String> {
    let response = request
        .timeout(Duration::from_secs(10))
        .header("User-Agent", "openoxide-laravel")
        .header("Accept", "application/json")
        .header("Authorization", authorization)
        .await
        .map_err(|e| format!("Could not reach the provider: {e}"))?;

    if !response.successful() {
        return Err(format!("The provider returned HTTP {}.", response.status().as_u16()));
    }

    Ok(response)
}

/// GitLab and Gitea link to the next page. A Gitea may also cap pages below the size asked for,
/// so a short page alone does not mean the last one.
async fn linked_pages<T: DeserializeOwned>(
    url: &str,
    size_key: &str,
    size: u32,
    authorization: &str,
) -> Result<Vec<T>, String> {
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let request = client::get(url).query([(size_key, size), ("page", page)]);
        let response = fetch(request, authorization).await?;
        let linked = response
            .header("link")
            .is_some_and(|link| link.contains(r#"rel="next""#));
        let batch: Vec<T> = decode(&response)?;
        let more = !batch.is_empty() && (linked || batch.len() == size as usize);
        all.extend(batch);
        if !more {
            break;
        }
    }

    Ok(all)
}

/// Walks `page=N` until a page comes back short.
async fn paginate<T, F>(
    url: &str,
    size_key: &str,
    size: u32,
    fetch: impl Fn(PendingRequest) -> F,
) -> Result<Vec<T>, String>
where
    F: Future<Output = Result<Vec<T>, String>>,
{
    let mut all = Vec::new();
    for page in 1..=MAX_PAGES {
        let request = client::get(url).query([(size_key, size), ("page", page)]);
        let batch = fetch(request).await?;
        let full = batch.len() == size as usize;
        all.extend(batch);
        if !full {
            break;
        }
    }

    Ok(all)
}

async fn github_repositories(provider: &GitProvider) -> Result<Vec<Repository>, String> {
    let api = git::github_api_base(provider.url.as_deref())?;

    if let Some(token) = setting(&provider.config_json, "access_token") {
        let url = format!("{api}/user/repos?sort=pushed");
        let repos: Vec<GithubRepository> =
            paginate(&url, "per_page", 100, |request| github_json(request, token)).await?;
        return Ok(repos.into_iter().map(Repository::from).collect());
    }

    let jwt = git::github_app_jwt(&provider.config_json)?;
    let installations = match git::configured_installation(&provider.config_json)? {
        Some(id) => vec![Installation { id }],
        None => {
            let url = format!("{api}/app/installations");
            paginate(&url, "per_page", 100, |request| github_json(request, &jwt)).await?
        }
    };
    if installations.is_empty() {
        return Err("Install the GitHub App on an account or organization first.".to_string());
    }

    let mut repos = Vec::new();
    for installation in installations {
        let token = git::github_installation_token(&api, &jwt, installation.id).await?;
        let url = format!("{api}/installation/repositories");
        let found = paginate(&url, "per_page", 100, |request| async {
            Ok(github_json::<InstallationRepositories>(request, &token)
                .await?
                .repositories)
        })
        .await?;
        repos.extend(found);
    }

    Ok(repos.into_iter().map(Repository::from).collect())
}

async fn github_branches(provider: &GitProvider, repo: &str) -> Result<Vec<Named>, String> {
    let api = git::github_api_base(provider.url.as_deref())?;
    let token = match setting(&provider.config_json, "access_token") {
        Some(token) => token.to_string(),
        None => {
            let jwt = git::github_app_jwt(&provider.config_json)?;
            let installation = git::github_repository_installation(&api, &jwt, repo).await?;
            git::github_installation_token(&api, &jwt, installation).await?
        }
    };

    let url = format!("{api}/repos/{repo}/branches");
    paginate(&url, "per_page", 100, |request| github_json(request, &token)).await
}

async fn gitlab_repositories(provider: &GitProvider) -> Result<Vec<Repository>, String> {
    let api = format!("{}/api/v4", self_hosted_api(provider));
    let authorization = token_authorization(provider, "Bearer")?;
    // Comma-separated group paths, each listed with its subgroups.
    let groups: Vec<&str> = setting(&provider.config_json, "group_name")
        .into_iter()
        .flat_map(|names| names.split(','))
        .map(|group| group.trim().trim_matches('/'))
        .filter(|group| !group.is_empty())
        .collect();

    let urls = if groups.is_empty() {
        vec![format!("{api}/projects?membership=true&order_by=last_activity_at")]
    } else {
        groups
            .into_iter()
            .map(|group| {
                let group = urlencoding::encode(group);
                format!(
                    "{api}/groups/{group}/projects?include_subgroups=true&with_shared=false&order_by=last_activity_at"
                )
            })
            .collect()
    };

    let mut projects: Vec<GitlabProject> = Vec::new();
    for url in urls {
        projects.extend(linked_pages(&url, "per_page", 100, &authorization).await?);
    }
    // A group and one of its subgroups may both be named.
    let mut seen = HashSet::new();
    projects.retain(|project| seen.insert(project.path_with_namespace.clone()));

    Ok(projects
        .into_iter()
        .map(|project| Repository {
            full_name: project.path_with_namespace,
            clone_url: project.http_url_to_repo,
            default_branch: project.default_branch.unwrap_or_else(|| "main".to_string()),
            private: project.visibility.as_deref() != Some("public"),
            avatar_url: project
                .avatar_url
                .or_else(|| project.namespace.and_then(|n| n.avatar_url))
                .or_else(|| project.owner.and_then(|o| o.avatar_url)),
        })
        .collect())
}

async fn gitea_repositories(provider: &GitProvider) -> Result<Vec<Repository>, String> {
    let url = format!("{}/api/v1/user/repos", self_hosted_api(provider));
    let authorization = token_authorization(provider, "token")?;
    // Gitea caps a page at 50 by default.
    let repos: Vec<GiteaRepository> = linked_pages(&url, "limit", 50, &authorization).await?;

    Ok(repos
        .into_iter()
        .map(|repo| Repository {
            full_name: repo.full_name,
            clone_url: repo.clone_url,
            default_branch: repo.default_branch.unwrap_or_else(|| "main".to_string()),
            private: repo.private,
            avatar_url: repo.owner.and_then(|owner| owner.avatar_url),
        })
        .collect())
}

async fn bitbucket_pages<T: DeserializeOwned>(first: String, authorization: &str) -> Result<Vec<T>, String> {
    let mut all = Vec::new();
    let mut next = Some(first);
    for _ in 0..MAX_PAGES {
        // The credentials only follow links that stay on the API.
        let Some(url) = next.take().filter(|url| url.starts_with(BITBUCKET_API)) else {
            break;
        };
        let page: BitbucketPage<T> = send(client::get(url), authorization).await?;
        all.extend(page.values);
        next = page.next;
    }

    Ok(all)
}

/// Bitbucket puts the account name into its clone links.
fn without_user(url: &str) -> String {
    match url.split_once("://").and_then(|(scheme, rest)| {
        let (_, host) = rest.split_once('@')?;
        Some(format!("{scheme}://{host}"))
    }) {
        Some(clean) => clean,
        None => url.to_string(),
    }
}

async fn bitbucket_repositories(provider: &GitProvider) -> Result<Vec<Repository>, String> {
    let config = &*provider.config_json;
    let authorization = git::bitbucket_authorization(config)?;
    let workspace = git::bitbucket_workspace(config).ok_or("Add the Bitbucket workspace to list its repositories.")?;
    let url = format!("{BITBUCKET_API}/repositories/{workspace}?pagelen=100&sort=-updated_on");
    let repos: Vec<BitbucketRepository> = bitbucket_pages(url, &authorization).await?;

    Ok(repos
        .into_iter()
        .filter_map(|repo| {
            let link = repo.links.clone.iter().find(|link| link.name == "https")?;
            Some(Repository {
                clone_url: without_user(&link.href),
                full_name: repo.full_name,
                default_branch: repo.mainbranch.map_or_else(|| "main".to_string(), |branch| branch.name),
                private: repo.is_private,
                avatar_url: repo
                    .workspace
                    .or(repo.owner)
                    .and_then(|owner| owner.links?.avatar)
                    .map(|avatar| avatar.href),
            })
        })
        .collect())
}
