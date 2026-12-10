use laravel::auth::Authenticated;
use laravel::http::Query;
use laravel::prelude::*;
use laravel::url;

use crate::http::dto::git_providers::OauthCallbackQuery;
use crate::http::handlers::git_providers;
use crate::models::{GitProvider, GitProviderPolicy, User};
use crate::services::git_oauth;

const PENDING: &str = "git_oauth";
pub const CALLBACK_PATH: &str = "/git-providers/oauth/callback";

#[derive(serde::Serialize, serde::Deserialize)]
struct Pending {
    provider_id: u64,
    state: String,
    redirect_uri: String,
}

fn back(message: impl Into<String>) -> Redirect {
    redirect!(git_providers::index).with("status", message.into())
}

/// Sends the browser to the provider to approve access.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    session: Session,
    git_provider: GitProvider,
) -> laravel::Result<Redirect> {
    user.authorize(GitProviderPolicy::update, &git_provider).await?;

    let pending = Pending {
        provider_id: git_provider.id,
        state: uuid::Uuid::new_v4().simple().to_string(),
        redirect_uri: url::to(CALLBACK_PATH),
    };
    let target = match git_oauth::authorization_url(&git_provider, &pending.redirect_uri, &pending.state) {
        Ok(target) => target,
        Err(message) => return Ok(back(message)),
    };
    session.put(PENDING, &pending);

    Ok(Redirect::to(target))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Query(query): Query<OauthCallbackQuery>,
) -> laravel::Result<Redirect> {
    let Some(pending) = session
        .pull::<Pending>(PENDING)
        .filter(|pending| query.state.as_deref() == Some(pending.state.as_str()))
    else {
        return Ok(back("The sign-in link expired or is invalid. Start again."));
    };
    let Some(code) = query.code.as_deref().filter(|code| !code.is_empty()) else {
        return Ok(back("The provider did not authorize access."));
    };
    let mut git_provider = GitProvider::find_or_fail(pending.provider_id).await?;
    user.authorize(GitProviderPolicy::update, &git_provider).await?;

    Ok(
        match git_oauth::exchange_code(&mut git_provider, code, &pending.redirect_uri).await {
            Ok(()) => back("Git provider authorized."),
            Err(message) => back(message),
        },
    )
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut git_provider: GitProvider,
) -> laravel::Result<Redirect> {
    user.authorize(GitProviderPolicy::update, &git_provider).await?;

    Ok(match git_oauth::refresh(&mut git_provider).await {
        Ok(()) => back("Access token refreshed."),
        Err(message) => back(message),
    })
}
