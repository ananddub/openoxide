use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

use crate::http::handlers::notifications::unread_count;
use crate::models::User;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;

        let unread = match &user {
            Some(user) => unread_count(user.id).await?,
            None => 0,
        };

        Ok(props! {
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

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }
}
