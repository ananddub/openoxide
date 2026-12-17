use laravel::config::broadcasting::{Broadcasting, ConnectionConfig};
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::http::handlers::notifications::unread_count;
use crate::models::User;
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

        let current = current_version();
        let latest = release::cached().await.manifest.map(|manifest| manifest.version);
        let available = latest
            .as_deref()
            .is_some_and(|latest| release::is_newer(latest, &current));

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
            },
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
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
