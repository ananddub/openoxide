use laravel::auth::Authenticate;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::dto::errors::ApiError;
use crate::http::guards::ApiGuard;
use crate::http::handlers::{deployments, schedules, webhooks};
use crate::routes::{deploy_limit, webhook_limit};

pub fn routes(route: &mut Router) {
    // `/version` predates `/v1` and stays for clients that already call it...
    route.get("/version", version);
    route.get("/v1/version", version);
    // Authenticated by the payload's signature or token rather than a session.
    route
        .post("/webhooks/github", webhooks::github)
        .middleware(webhook_limit());
    route
        .post("/webhooks/gitlab", webhooks::gitlab)
        .middleware(webhook_limit());
    route
        .post("/webhooks/gitea", webhooks::gitea)
        .middleware(webhook_limit());
    route
        .post("/webhooks/bitbucket", webhooks::bitbucket)
        .middleware(webhook_limit());

    route.middleware(Authenticate::via::<ApiGuard>()).group(|route| {
        route.get("/v1/deployments", deployments::api_list);
        route.get("/v1/deployments/{deployment}", deployments::api_get);
        route
            .post("/v1/services/{service}/deployments", deployments::api_deploy)
            .middleware(deploy_limit());
        route
            .post("/v1/services/{service}/deploy", deployments::api_deploy)
            .middleware(deploy_limit());
        route.post("/v1/deployments/{deployment}/cancel", deployments::api_cancel);
        route.get("/v1/schedules/{schedule}", schedules::api_get);
        route.post("/v1/schedules/{schedule}/run", schedules::api_run);
    });

    route.fallback(async || Err::<(), _>(ApiError::not_found()));
}

async fn version() -> Json<Value> {
    Json(json!({ "laravel": laravel::VERSION }))
}
