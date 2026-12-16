use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::model::update;
use laravel::prelude::*;

use crate::models::{ApiToken, User};

/// Guards `/api/v1` with the bearer tokens users issue under account settings.
#[singleton]
pub struct ApiGuard;

impl RequestGuard for ApiGuard {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let Some(token) = request.bearer_token() else {
            return Ok(None);
        };
        let Some(mut token) = ApiToken::query()
            .filter(ApiToken::token_hash.eq(ApiToken::hash(token)))
            .first()
            .await?
        else {
            return Ok(None);
        };
        // Written at most once a minute, so a busy client does not write on every request.
        if token
            .last_used_at
            .is_none_or(|at| at < (laravel::now() - 1.minutes()).into())
        {
            update!(token {
                last_used_at: Some(laravel::now()),
            })
            .await?;
        }

        User::find(token.user_id).await
    }
}
