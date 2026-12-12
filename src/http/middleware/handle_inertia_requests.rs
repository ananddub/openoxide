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

        let current = current_version();
        let latest = release::cached().await.manifest.map(|manifest| manifest.version);
        let available = latest
            .as_deref()
            .is_some_and(|latest| release::is_newer(latest, &current));

        Ok(props! {
            appVersion => props! {
                current => current,
                latest => latest,
                updateAvailable => available,
            },
            unreadNotifications => unread,
            name => laravel::config().app.name.clone(),
            auth => props! {
                user => user,
            },
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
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
