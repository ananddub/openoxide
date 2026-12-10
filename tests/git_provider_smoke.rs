//! Opt-in checks against real accounts:
//! `cargo test --test git_provider_smoke -- --ignored`, with the variables each test names.

use std::collections::BTreeMap;

use app::models::{GitProvider, User};
use app::services::git::probe_provider;
use app::services::git_listing::repositories;
use laravel::model::create;
use laravel::testing::prelude::*;

/// Reads `(setting, VARIABLE)` pairs, failing loudly so a requested smoke test never passes unrun.
fn from_env(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(key, variable)| {
            let value = std::env::var(variable).unwrap_or_else(|_| panic!("set {variable}"));
            (key.to_string(), value)
        })
        .collect()
}

/// Probes the account, then lists what it can see.
async fn check(kind: &str, url: Option<&str>, config: BTreeMap<String, String>) {
    probe_provider(kind, url, &config).await.unwrap();
    let user = User::factory().create().await.unwrap();
    let created = create!(GitProvider {
        user_id: user.id,
        name: kind,
        provider_type: kind,
        url: url,
        config_json: &config,
        configured: true,
    })
    .await
    .unwrap();
    let provider = GitProvider::find_or_fail(created.id).await.unwrap();
    repositories(&provider).await.unwrap();
}

#[laravel::test]
#[ignore = "needs GITHUB_SMOKE_TOKEN"]
async fn github_cloud_accepts_a_real_token(_app: Application) {
    let config = from_env(&[("access_token", "GITHUB_SMOKE_TOKEN")]);
    check("github", None, config).await;
}

#[laravel::test]
#[ignore = "needs GITLAB_SMOKE_TOKEN, and GITLAB_SMOKE_URL for a GitLab CE server"]
async fn gitlab_accepts_a_real_token(_app: Application) {
    let config = from_env(&[("access_token", "GITLAB_SMOKE_TOKEN")]);
    let url = std::env::var("GITLAB_SMOKE_URL").ok();
    check("gitlab", url.as_deref(), config).await;
}

#[laravel::test]
#[ignore = "needs BITBUCKET_SMOKE_EMAIL, BITBUCKET_SMOKE_API_TOKEN and BITBUCKET_SMOKE_WORKSPACE"]
async fn bitbucket_cloud_accepts_a_real_token(_app: Application) {
    let config = from_env(&[
        ("email", "BITBUCKET_SMOKE_EMAIL"),
        ("api_token", "BITBUCKET_SMOKE_API_TOKEN"),
        ("workspace", "BITBUCKET_SMOKE_WORKSPACE"),
    ]);
    check("bitbucket", None, config).await;
}
