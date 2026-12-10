use hmac::{Hmac, Mac};
use laravel::http::{Json, StatusCode};
use laravel::model::update;
use laravel::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::actions;
use crate::http::dto::errors::ApiError;
use crate::models::{Deployment, GitProvider, Project, Service, ServiceKind, User};
use crate::services::deploy::repository_aliases;

/// A delivery, reduced to what deciding on a deployment needs.
struct Delivery {
    kind: &'static str,
    id: Option<String>,
    /// Empty for pings, tags and deletions, which are only acknowledged.
    pushes: Vec<Push>,
}

struct Push {
    /// Every address the sender gives the repository: web, HTTPS clone and SSH clone.
    repositories: Vec<String>,
    branch: String,
    commit: Option<String>,
}

/// How the sender proves it knows a webhook secret.
enum Proof {
    Signature(Vec<u8>),
    Token(String),
}

impl Proof {
    fn matches(&self, secret: &str, body: &[u8]) -> bool {
        if secret.is_empty() {
            return false;
        }
        match self {
            Self::Signature(signature) => {
                let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret.as_bytes()) else {
                    return false;
                };
                mac.update(body);
                mac.verify_slice(signature).is_ok()
            }
            // Digests are compared so the time taken says nothing about the secret.
            Self::Token(token) => Sha256::digest(token) == Sha256::digest(secret),
        }
    }
}

/// GitHub's payload, which Gitea shares.
#[derive(Deserialize)]
struct RefPush {
    #[serde(rename = "ref")]
    reference: Option<String>,
    after: Option<String>,
    #[serde(default)]
    deleted: bool,
    repository: Option<HtmlRepository>,
}

#[derive(Deserialize)]
struct HtmlRepository {
    html_url: String,
    clone_url: Option<String>,
    ssh_url: Option<String>,
}

#[derive(Deserialize)]
struct GitlabPush {
    #[serde(rename = "ref")]
    reference: String,
    after: String,
    project: GitlabProject,
}

#[derive(Deserialize)]
struct GitlabProject {
    web_url: String,
    git_http_url: Option<String>,
    git_ssh_url: Option<String>,
}

#[derive(Deserialize)]
struct BitbucketPush {
    push: BitbucketChanges,
    repository: BitbucketRepository,
}

#[derive(Deserialize)]
struct BitbucketChanges {
    changes: Vec<BitbucketChange>,
}

#[derive(Deserialize)]
struct BitbucketChange {
    new: Option<BitbucketRef>,
}

#[derive(Deserialize)]
struct BitbucketRef {
    #[serde(rename = "type")]
    kind: String,
    name: String,
    target: Option<BitbucketCommit>,
}

#[derive(Deserialize)]
struct BitbucketCommit {
    hash: String,
}

#[derive(Deserialize)]
struct BitbucketRepository {
    links: BitbucketLinks,
}

#[derive(Deserialize)]
struct BitbucketLinks {
    html: BitbucketLink,
}

#[derive(Deserialize)]
struct BitbucketLink {
    href: String,
}

/// A webhook may be configured to send JSON or a form with the JSON in `payload`.
fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Option<T> {
    match form_payload(body) {
        Some(payload) => serde_json::from_str(&payload).ok(),
        None => serde_json::from_slice(body).ok(),
    }
}

fn form_payload(body: &[u8]) -> Option<String> {
    let form = std::str::from_utf8(body.strip_prefix(b"payload=")?)
        .ok()?
        .replace('+', " ");
    Some(urlencoding::decode(&form).ok()?.into_owned())
}

fn branch_of(reference: &str) -> Option<String> {
    reference.strip_prefix("refs/heads/").map(str::to_string)
}

fn ref_push(body: &[u8]) -> Option<Push> {
    let push: RefPush = parse(body)?;
    let deleted = push.deleted || push.after.as_deref().is_some_and(is_null_commit);

    let branch = branch_of(push.reference.as_deref()?).filter(|_| !deleted)?;
    let repository = push.repository?;

    Some(Push {
        branch,
        repositories: [Some(repository.html_url), repository.clone_url, repository.ssh_url]
            .into_iter()
            .flatten()
            .collect(),
        commit: push.after,
    })
}

fn is_null_commit(commit: &str) -> bool {
    !commit.is_empty() && commit.bytes().all(|b| b == b'0')
}

fn gitlab_push(body: &[u8]) -> Option<Push> {
    let push: GitlabPush = parse(body)?;

    Some(Push {
        branch: branch_of(&push.reference).filter(|_| !is_null_commit(&push.after))?,
        repositories: [
            Some(push.project.web_url),
            push.project.git_http_url,
            push.project.git_ssh_url,
        ]
        .into_iter()
        .flatten()
        .collect(),
        commit: Some(push.after),
    })
}

fn bitbucket_pushes(body: &[u8]) -> Vec<Push> {
    let Some(push) = parse::<BitbucketPush>(body) else {
        return Vec::new();
    };
    let repository = push.repository.links.html.href;

    push.push
        .changes
        .into_iter()
        .filter_map(|change| change.new.filter(|new| new.kind == "branch"))
        .map(|new| Push {
            repositories: vec![repository.clone()],
            branch: new.name,
            commit: new.target.map(|target| target.hash),
        })
        .collect()
}

fn decode_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

fn prefixed_signature(request: &Request, header: &str) -> Option<Proof> {
    request
        .header(header)
        .and_then(|value| value.strip_prefix("sha256="))
        .and_then(decode_hex)
        .map(Proof::Signature)
}

/// `host/owner/repo`, however the remote is spelled.
fn repository_key(url: &str) -> String {
    let url = url.trim().to_ascii_lowercase();
    let rest = match url.split_once("://") {
        Some((_, rest)) => rest.to_string(),
        None => url.replacen(':', "/", 1),
    };
    let rest = rest.split_once('@').map_or(rest.as_str(), |(_, rest)| rest);
    rest.trim_end_matches('/').trim_end_matches(".git").to_string()
}

fn is_git_sourced(service: &Service) -> bool {
    service.kind != ServiceKind::Database && !matches!(service.source_type.as_deref(), Some("RAW" | "DOCKER"))
}

/// The webhook secrets of providers of one kind; a GitHub App sets its own.
async fn provider_secrets(kind: &str, user_id: Option<u64>) -> laravel::Result<Vec<String>> {
    let mut query = GitProvider::query().filter(GitProvider::provider_type.eq(kind));
    if let Some(user_id) = user_id {
        query = query.filter(GitProvider::user_id.eq(user_id));
    }
    Ok(query
        .get()
        .await?
        .iter()
        .filter_map(|provider| {
            let config = &*provider.config_json;
            ["secret", "webhook_secret"]
                .iter()
                .find_map(|key| config.get(*key).filter(|secret| !secret.is_empty()))
                .cloned()
        })
        .collect())
}

fn unauthorized() -> laravel::Error {
    ApiError::response(StatusCode::UNAUTHORIZED, "invalid_signature", "Invalid signature.")
}

async fn deploy(delivery: Delivery, proof: Proof, body: &[u8]) -> laravel::Result<(StatusCode, Json<Value>)> {
    let signed = |secrets: &[String]| secrets.iter().any(|secret| proof.matches(secret, body));

    // A service may name its repository by the provider's internal address, or the sender may.
    let providers = GitProvider::query()
        .filter(GitProvider::provider_type.eq(delivery.kind))
        .get()
        .await?;
    let mut matched = Vec::new();
    for push in &delivery.pushes {
        let pushed: Vec<String> = push.repositories.iter().map(|url| repository_key(url)).collect();
        let candidates = Service::query()
            .filter(Service::auto_deploy.eq(true) & Service::branch.eq(push.branch.as_str()))
            .get()
            .await?;
        for service in candidates {
            let provider = providers
                .iter()
                .find(|provider| Some(provider.id) == service.git_provider_id);
            let tracks = service.repo_url.as_deref().is_some_and(|url| {
                let aliases = provider.map(|provider| repository_aliases(provider, url));
                std::iter::once(url.to_string())
                    .chain(aliases.into_iter().flatten())
                    .any(|url| pushed.contains(&repository_key(&url)))
            });
            if !tracks || !is_git_sourced(&service) {
                continue;
            }
            let project = Project::find_or_fail(service.project_id).await?;
            let mut secrets = provider_secrets(delivery.kind, Some(project.user_id)).await?;
            secrets.extend(service.webhook_token_encrypted.as_ref().map(|t| t.as_str().to_string()));
            if signed(&secrets) {
                matched.push((service, project.user_id, push.commit.clone()));
            }
        }
    }

    // A ping or a push nothing tracks is still acknowledged when the secret is one we know.
    if matched.is_empty() && !signed(&provider_secrets(delivery.kind, None).await?) {
        return Err(unauthorized());
    }

    let (mut queued, mut skipped) = (Vec::new(), Vec::new());
    for (service, user_id, commit) in matched {
        let owner = User::query().find_or_fail(user_id).await?;
        // A redelivery returns the deployment it already created.
        let request_id = delivery.id.as_ref().map(|id| format!("{}:{id}", delivery.kind));
        match actions::deployments::start(&owner, &service, request_id.as_deref()).await {
            Ok(deployment) => {
                update!(Deployment::query().filter(Deployment::id.eq(deployment.id)) {
                    commit_sha: commit,
                })
                .await?;
                queued.push(deployment.id);
            }
            Err(error) => {
                tracing::warn!(service = service.id, %error, "webhook deploy was not queued");
                skipped.push(service.id);
            }
        }
    }

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "deployments": queued, "skipped_services": skipped })),
    ))
}

fn header(request: &Request, name: &str) -> Option<String> {
    request.header(name).map(str::to_string)
}

pub async fn github(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let proof = prefixed_signature(&request, "x-hub-signature-256").ok_or_else(unauthorized)?;
    let body = request.content().ok_or_else(unauthorized)?.to_vec();
    let pushes = match request.header("x-github-event") {
        Some("push") => ref_push(&body).into_iter().collect(),
        _ => Vec::new(),
    };
    let delivery = Delivery {
        kind: "github",
        id: header(&request, "x-github-delivery"),
        pushes,
    };

    deploy(delivery, proof, &body).await
}

/// GitLab sends the secret itself rather than a signature.
pub async fn gitlab(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let proof = header(&request, "x-gitlab-token")
        .map(Proof::Token)
        .ok_or_else(unauthorized)?;
    let body = request.content().ok_or_else(unauthorized)?.to_vec();
    let pushes = match request.header("x-gitlab-event") {
        Some("Push Hook") => gitlab_push(&body).into_iter().collect(),
        _ => Vec::new(),
    };
    let delivery = Delivery {
        kind: "gitlab",
        id: header(&request, "x-gitlab-event-uuid"),
        pushes,
    };

    deploy(delivery, proof, &body).await
}

pub async fn gitea(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let proof = request
        .header("x-gitea-signature")
        .and_then(decode_hex)
        .map(Proof::Signature)
        .or_else(|| prefixed_signature(&request, "x-hub-signature-256"))
        .ok_or_else(unauthorized)?;
    let body = request.content().ok_or_else(unauthorized)?.to_vec();
    let pushes = match request.header("x-gitea-event") {
        Some("push") => ref_push(&body).into_iter().collect(),
        _ => Vec::new(),
    };
    let delivery = Delivery {
        kind: "gitea",
        id: header(&request, "x-gitea-delivery"),
        pushes,
    };

    // Gitea signs the JSON itself, even when it is sent as a form.
    let signed = form_payload(&body).map_or_else(|| body.clone(), String::into_bytes);

    deploy(delivery, proof, &signed).await
}

pub async fn bitbucket(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let proof = prefixed_signature(&request, "x-hub-signature").ok_or_else(unauthorized)?;
    let body = request.content().ok_or_else(unauthorized)?.to_vec();
    let pushes = match request.header("x-event-key") {
        Some("repo:push") => bitbucket_pushes(&body),
        _ => Vec::new(),
    };
    let delivery = Delivery {
        kind: "bitbucket",
        id: header(&request, "x-request-uuid"),
        pushes,
    };

    deploy(delivery, proof, &body).await
}
