use laravel::config::broadcasting::{Broadcasting, ConnectionConfig};
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use serde::Serialize;

use crate::http::handlers::notifications::unread_count;
use crate::http::handlers::workspaces::WorkspaceSettings;
use crate::models::{User, Workspace, WorkspaceRole};
use crate::services::update::{current_version, release};

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;

        let unread = match &user {
            Some(user) => unread_count(user.id).await?,
            None => 0,
        };

        let panel_admin = match &user {
            Some(user) => user.is_panel_admin().await?,
            None => false,
        };

        let workspaces = match &user {
            Some(user) => Some(Box::pin(workspaces(user)).await?),
            None => None,
        };

        let current = current_version();
        let latest = release::cached().await.manifest.map(|manifest| manifest.version);
        let available = latest
            .as_deref()
            .is_some_and(|latest| release::is_newer(latest, &current));

        let settings_user = user.clone();

        Ok(props! {
            reverbKey => reverb_key(),
            appVersion => props! {
                current => current,
                latest => latest,
                updateAvailable => available,
            },
            unreadNotifications => unread,
            name => laravel::config().app.name.clone(),
            auth => props! {
                user => user,
                isPanelAdmin => panel_admin,
                workspaces => workspaces,
            },
            workspaceSettings => inertia::optional(async move || match settings_user {
                Some(user) => WorkspaceSettings::load(&user).await.map(Some),
                None => Ok(None),
            }),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}

#[derive(Serialize)]
struct WorkspaceSummary {
    id: u64,
    name: String,
    slug: String,
    role: WorkspaceRole,
    is_personal: bool,
    photo_url: Option<String>,
    starred: bool,
}

#[derive(Serialize)]
struct Workspaces {
    active: WorkspaceSummary,
    all: Vec<WorkspaceSummary>,
}

async fn workspaces(user: &User) -> laravel::Result<Workspaces> {
    let active = Workspace::active(user).await?;
    let listed = Workspace::for_user(user.id).await?;
    let starred = listed
        .iter()
        .any(|(w, _, starred)| *starred && w.id == active.workspace.id);
    let all = listed
        .into_iter()
        .map(|(workspace, role, starred)| summary(workspace, role, starred))
        .collect();

    Ok(Workspaces {
        active: summary(active.workspace, active.role, starred),
        all,
    })
}

fn summary(workspace: Workspace, role: WorkspaceRole, starred: bool) -> WorkspaceSummary {
    let photo_url = workspace.photo_url();
    WorkspaceSummary {
        id: workspace.id,
        name: workspace.name,
        slug: workspace.slug,
        role,
        is_personal: workspace.is_personal,
        photo_url,
        starred,
    }
}

/// Read at runtime: a prebuilt image cannot know the key each install generates.
fn reverb_key() -> Option<String> {
    let broadcasting = laravel::config().section::<Broadcasting>().clone();
    match broadcasting.connections.get(&broadcasting.default) {
        Some(ConnectionConfig::Reverb(reverb)) => Some(reverb.key.clone()),
        _ => None,
    }
}

/// History encryption needs `crypto.subtle`, which browsers only expose on HTTPS or localhost,
/// so over plain HTTP (an IP, a LAN host) Inertia would throw "Unable to encrypt history".
/// The scheme honours X-Forwarded-Proto only from trusted proxies. Must run after `HandleInertiaRequests`.
pub struct EncryptHistoryOnHttps;

impl laravel::http::Middleware for EncryptHistoryOnHttps {
    async fn handle(&self, request: Request, next: laravel::http::Next) -> laravel::Result<laravel::http::Response> {
        if request.full_url().starts_with("https://") {
            inertia::encrypt_history(true)?;
        }
        Ok(next.run(request).await)
    }
}

/// Browsers only honour HSTS over HTTPS. The scheme honours X-Forwarded-Proto only from trusted proxies.
pub struct StrictTransportSecurity;

impl laravel::http::Middleware for StrictTransportSecurity {
    async fn handle(&self, request: Request, next: laravel::http::Next) -> laravel::Result<laravel::http::Response> {
        let https = request.full_url().starts_with("https://");
        let response = next.run(request).await;
        Ok(if https {
            response.with_header("strict-transport-security", "max-age=31536000; includeSubDomains")
        } else {
            response
        })
    }
}
