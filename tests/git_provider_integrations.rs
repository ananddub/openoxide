//! The behaviour every Git provider shares, checked across all four, plus their own APIs.

use std::collections::BTreeMap;

use app::jobs::DeployService;
use app::models::{Deployment, GitProvider, Project, Server, Service, ServiceKind, User};
use app::services::deploy::{RepositoryAuth, repository_auth};
use app::services::git::probe_provider;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, Mac};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use sha2::Sha256;

const KINDS: [&str; 4] = ["github", "gitlab", "gitea", "bitbucket"];

fn config(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

async fn provider(user: &User, kind: &str, url: Option<&str>, pairs: &[(&str, &str)]) -> laravel::Result<GitProvider> {
    let config = config(pairs);
    let created = create!(GitProvider {
        user_id: user.id,
        name: kind,
        provider_type: kind,
        url: url,
        config_json: &config,
        configured: true,
    })
    .await?;
    GitProvider::find_or_fail(created.id).await
}

fn credentials(kind: &str, token: &'static str) -> Vec<(&'static str, &'static str)> {
    match kind {
        "bitbucket" => vec![("email", "me@acme.com"), ("api_token", token), ("workspace", "acme")],
        _ => vec![("access_token", token)],
    }
}

fn authorization(kind: &str, token: &str) -> String {
    match kind {
        "gitea" => format!("token {token}"),
        "bitbucket" => format!("Basic {}", STANDARD.encode(format!("me@acme.com:{token}"))),
        _ => format!("Bearer {token}"),
    }
}

#[laravel::test]
async fn every_provider_can_be_saved_edited_and_deleted_without_leaking_secrets(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let secrets = [
        "access_token",
        "api_token",
        "app_password",
        "client_secret",
        "private_key",
        "secret",
        "ssh_private_key",
    ];

    for kind in KINDS {
        let mut sent: BTreeMap<String, String> = secrets
            .iter()
            .map(|key| (key.to_string(), format!("hidden-{kind}-{key}")))
            .collect();
        sent.extend(config(&[
            ("email", "me@acme.com"),
            ("internal_url", "http://git.internal"),
            ("group_name", "platform"),
        ]));

        app.post("/git-providers")
            .acting_as(&user)
            .form([
                ("name", kind),
                ("provider_type", kind),
                ("config_json", serde_json::to_string(&sent)?.as_str()),
            ])
            .await
            .assert_redirect_to("/git-providers");
        let saved = GitProvider::query()
            .filter(GitProvider::name.eq(kind))
            .first()
            .await?
            .expect("stored");
        assert_eq!(*saved.config_json, sent, "{kind}");

        app.get("/git-providers")
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_see("me@acme.com")
            .assert_see("git.internal")
            .assert_see("ssh_private_key")
            .assert_dont_see("hidden-");

        let blanks: BTreeMap<&str, &str> = secrets.iter().map(|key| (*key, "")).collect();
        app.patch(format!("/git-providers/{}", saved.id))
            .acting_as(&user)
            .json(json!({ "config_json": serde_json::to_string(&blanks)? }))
            .await
            .assert_redirect_to("/git-providers");
        assert_eq!(*GitProvider::find_or_fail(saved.id).await?.config_json, sent, "{kind}");

        app.delete(format!("/git-providers/{}", saved.id))
            .acting_as(&user)
            .await
            .assert_redirect_to("/git-providers");
        assert!(GitProvider::find(saved.id).await?.is_none());
    }

    Ok(())
}

#[laravel::test]
async fn probes_accept_good_tokens_and_report_rejected_ones(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("*", |request: &Request| {
        let header = request.header("authorization").unwrap_or_default();
        let basic = |token: &str| authorization("bitbucket", token);
        if header.ends_with("good") || header == basic("good") {
            200
        } else if header.ends_with("scopeless") || header == basic("scopeless") {
            403
        } else {
            401
        }
    });

    for kind in KINDS {
        probe_provider(kind, None, &config(&credentials(kind, "good")))
            .await
            .unwrap_or_else(|error| panic!("{kind}: {error}"));
        for (token, status) in [("bad", "HTTP 401"), ("scopeless", "HTTP 403")] {
            let error = probe_provider(kind, None, &config(&credentials(kind, token)))
                .await
                .unwrap_err();
            assert!(error.contains(status), "{kind}: {error}");
        }
    }

    probe_provider(
        "gitlab",
        Some("https://git.acme.com"),
        &config(&[("access_token", "good"), ("internal_url", "http://gitlab.lan")]),
    )
    .await
    .unwrap();
    http.assert_sent(|request| request.url() == "http://gitlab.lan/api/v4/user");

    Ok(())
}

#[laravel::test]
async fn bitbucket_app_passwords_and_enterprise_github_apps_are_probed(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with(
        "git.acme.com/api/v3/app/installations/42/access_tokens",
        json!({ "token": "ghs" }),
    );

    probe_provider("bitbucket", None, &config(&[("username", "me"), ("app_password", "p")]))
        .await
        .unwrap();
    let key = include_str!("support/github_app_test_key.pem");
    probe_provider(
        "github",
        Some("https://git.acme.com"),
        &config(&[("app_id", "7"), ("installation_id", "42"), ("private_key", key)]),
    )
    .await
    .unwrap();

    http.assert_sent(|request| request.has_header("authorization", &format!("Basic {}", STANDARD.encode("me:p"))));
    http.assert_sent(|request| request.url() == "https://git.acme.com/api/v3/app");

    Ok(())
}

fn fake_listings() -> client::HttpFake {
    let allow = |request: &Request, body: serde_json::Value| {
        let header = request.header("authorization").unwrap_or_default();
        if header.ends_with("good") || header == authorization("bitbucket", "good") {
            client::response().json(body)
        } else {
            client::response().status(401)
        }
    };

    client::fake()
        .with("api.github.com/user/repos*", move |r: &Request| {
            allow(
                r,
                json!([{ "full_name": "acme/secret", "clone_url": "https://github.com/acme/secret.git",
                    "default_branch": "trunk", "private": true }]),
            )
        })
        .with("api.github.com/repos/acme/secret/branches*", move |r: &Request| {
            allow(r, json!([{ "name": "trunk" }]))
        })
        .with(
            "gitlab.com/api/v4/projects/acme%2Fsecret/repository/branches*",
            move |r: &Request| allow(r, json!([{ "name": "trunk" }])),
        )
        .with("gitlab.com/api/v4/groups/Acme/projects?*", move |r: &Request| {
            let project = |path: &str| {
                json!({ "path_with_namespace": path, "http_url_to_repo": format!("https://gitlab.com/{path}.git"),
                    "default_branch": "trunk", "visibility": "private" })
            };
            allow(r, json!([project("acme/secret")]))
        })
        .with("gitea.com/api/v1/user/repos*", move |r: &Request| {
            allow(
                r,
                json!([{ "full_name": "acme/secret", "clone_url": "https://gitea.com/acme/secret.git",
                    "default_branch": "trunk", "private": true }]),
            )
        })
        .with("gitea.com/api/v1/repos/acme/secret/branches*", move |r: &Request| {
            allow(r, json!([{ "name": "trunk" }]))
        })
        .with(
            "api.bitbucket.org/2.0/repositories/acme/secret/refs/branches*",
            move |r: &Request| allow(r, json!({ "values": [{ "name": "trunk" }] })),
        )
        .with("api.bitbucket.org/2.0/repositories/acme?*", move |r: &Request| {
            allow(
                r,
                json!({ "values": [{ "full_name": "acme/secret", "is_private": true,
                        "mainbranch": { "name": "trunk" },
                        "links": { "clone": [{ "name": "https", "href": "https://me@bitbucket.org/acme/secret.git" }] } }],
                    "next": "https://evil.example.com/steal" }),
            )
        })
        .prevent_stray_requests()
}

#[laravel::test]
async fn private_repositories_and_branches_are_listed_only_with_a_valid_token(app: Application) -> laravel::Result<()> {
    let _http = fake_listings();

    for kind in KINDS {
        for (token, valid) in [("good", true), ("bad", false)] {
            let user = User::factory().create().await?;
            let mut pairs = credentials(kind, token);
            if kind == "gitlab" {
                pairs.push(("group_name", "Acme"));
            }
            let provider = provider(&user, kind, None, &pairs).await?;

            let repos = app
                .get(format!("/git-providers/{}/repos", provider.id))
                .acting_as(&user)
                .await;
            let branches = app
                .get(format!("/git-providers/{}/branches?repo=acme/secret", provider.id))
                .acting_as(&user)
                .await;
            if valid {
                repos
                    .assert_ok()
                    .assert_see("acme/secret")
                    .assert_see(r#""private":true"#)
                    .assert_dont_see("elsewhere/other")
                    .assert_dont_see("me@bitbucket.org");
                branches.assert_ok().assert_see("trunk");
            } else {
                repos.assert_ok().assert_see("HTTP 401").assert_dont_see("acme/secret");
                branches.assert_ok().assert_see("HTTP 401").assert_dont_see("trunk");
            }
        }
    }

    Ok(())
}

const CLIENT: [(&str, &str); 2] = [("client_id", "app-id"), ("client_secret", "app-secret")];

#[laravel::test]
async fn gitlab_and_gitea_sign_in_with_oauth(app: Application) -> laravel::Result<()> {
    for (kind, authorize, token) in [
        ("gitlab", "/oauth/authorize", "/oauth/token"),
        ("gitea", "/login/oauth/authorize", "/login/oauth/access_token"),
    ] {
        let user = User::factory().create().await?;
        let provider = provider(&user, kind, Some("https://git.acme.com"), &CLIENT).await?;
        let http = client::fake().with(
            "*",
            json!({ "access_token": "fresh", "refresh_token": "next", "expires_in": 7200 }),
        );

        let redirect = app
            .get(format!("/git-providers/{}/oauth/authorize", provider.id))
            .acting_as(&user)
            .await;
        let location = redirect.header("location").expect("redirects").to_string();
        assert!(
            location.starts_with(&format!("https://git.acme.com{authorize}?")),
            "{location}"
        );
        assert!(location.contains("client_id=app-id"));
        if kind == "gitlab" {
            assert!(
                location.contains("&scope=read_user%20read_api%20read_repository&"),
                "{location}"
            );
        }
        assert!(!location.contains("app-secret"));

        let pending = json!({ "git_oauth": {
            "provider_id": provider.id, "state": "s1",
            "redirect_uri": "http://panel.test/git-providers/oauth/callback",
        }});
        app.get("/git-providers/oauth/callback?code=c1&state=forged")
            .acting_as(&user)
            .with_session(pending.clone())
            .await
            .assert_redirect_to("/git-providers");
        http.assert_nothing_sent();

        app.get("/git-providers/oauth/callback?code=c1&state=s1")
            .acting_as(&user)
            .with_session(pending)
            .await
            .assert_redirect_to("/git-providers");
        http.assert_sent(|request| {
            request.url() == format!("https://git.acme.com{token}")
                && request.data()["grant_type"] == "authorization_code"
                && request.data()["code"] == "c1"
                && request.data()["client_secret"] == "app-secret"
        });
        let saved = GitProvider::find_or_fail(provider.id).await?;
        assert!(saved.configured);
        assert_eq!(saved.config_json["access_token"], "fresh");
        assert_eq!(saved.config_json["refresh_token"], "next");

        app.post(format!("/git-providers/{}/oauth/refresh", provider.id))
            .acting_as(&user)
            .await
            .assert_redirect_to("/git-providers");
        http.assert_sent(|request| {
            request.data()["grant_type"] == "refresh_token" && request.data()["refresh_token"] == "next"
        });
        GitProvider::find_or_fail(provider.id).await?.delete().await?;
    }

    Ok(())
}

#[laravel::test]
async fn an_expiring_token_is_refreshed_before_listing(app: Application) -> laravel::Result<()> {
    for kind in ["gitlab", "gitea"] {
        let user = User::factory().create().await?;
        let mut pairs = CLIENT.to_vec();
        pairs.extend([("access_token", "stale"), ("refresh_token", "r1"), ("expires_at", "1")]);
        let provider = provider(&user, kind, Some("https://git.acme.com"), &pairs).await?;
        let http = client::fake()
            .with(
                "*oauth/*",
                json!({ "access_token": "fresh", "refresh_token": "r2", "expires_in": 7200 }),
            )
            .with("*", json!([]));

        for _ in 0..2 {
            app.get(format!("/git-providers/{}/repos", provider.id))
                .acting_as(&user)
                .await
                .assert_ok();
        }

        // One refresh, then two listings with the new token.
        http.assert_sent_count(3);
        http.assert_sent(|request| {
            request
                .header("authorization")
                .is_some_and(|header| header.ends_with("fresh"))
        });
        assert_eq!(
            GitProvider::find_or_fail(provider.id).await?.config_json["refresh_token"],
            "r2"
        );
        GitProvider::find_or_fail(provider.id).await?.delete().await?;
    }

    Ok(())
}

#[laravel::test]
async fn oauth_is_refused_to_strangers_and_a_typed_token_replaces_the_grant(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let mut pairs = CLIENT.to_vec();
    pairs.extend([("refresh_token", "r1"), ("expires_at", "1")]);
    let provider = provider(&user, "gitlab", None, &pairs).await?;

    app.get(format!("/git-providers/{}/oauth/authorize", provider.id))
        .acting_as(&stranger)
        .await
        .assert_forbidden();

    app.patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .json(json!({ "config_json": r#"{"access_token":"typed"}"# }))
        .await
        .assert_redirect_to("/git-providers");
    let saved = GitProvider::find_or_fail(provider.id).await?;
    assert!(!saved.config_json.contains_key("refresh_token"));
    assert!(!saved.config_json.contains_key("expires_at"));

    Ok(())
}

#[laravel::test]
async fn every_provider_offers_its_credentials_only_to_its_own_host(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    for (kind, host, expected) in [
        ("github", "github.com", "x-access-token:t"),
        ("gitlab", "gitlab.com", "oauth2:t"),
        ("gitea", "gitea.com", "oauth2:t"),
        ("bitbucket", "bitbucket.org", "x-bitbucket-api-token-auth:t"),
    ] {
        let mut pairs = credentials(kind, "t");
        pairs.push(("ssh_private_key", "KEY"));
        let provider = provider(&user, kind, None, &pairs).await?;
        let url = format!("https://{host}/acme/secret.git");

        assert_eq!(
            repository_auth(&provider, &url),
            Some(RepositoryAuth::Token {
                url: url.clone(),
                token: expected.into()
            }),
            "{kind}"
        );
        assert_eq!(repository_auth(&provider, "https://evil.example.com/a/b"), None);
        assert_eq!(
            repository_auth(&provider, &format!("git@{host}:acme/secret.git")),
            Some(RepositoryAuth::SshKey {
                provider_id: provider.id,
                key: "KEY".into()
            }),
            "{kind}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn gitlab_groups_are_listed_from_their_own_endpoint(app: Application) -> laravel::Result<()> {
    let project = |path: &str| json!({ "path_with_namespace": path, "http_url_to_repo": format!("https://gitlab.com/{path}.git") });
    let http = client::fake()
        .with(
            "gitlab.com/api/v4/groups/acme/projects?*",
            json!([project("acme/shop"), project("acme/web/site")]),
        )
        .with(
            "gitlab.com/api/v4/groups/acme%2Fweb/projects?*",
            json!([project("acme/web/site")]),
        )
        .prevent_stray_requests();
    let user = User::factory().create().await?;
    let provider = provider(
        &user,
        "gitlab",
        None,
        &[("access_token", "t"), ("group_name", " /acme/, acme/web ")],
    )
    .await?;

    let response = app
        .get(format!("/git-providers/{}/repos", provider.id))
        .acting_as(&user)
        .await;
    response.assert_ok().assert_see("acme/shop");
    assert_eq!(response.text().matches(r#""full_name":"acme/web/site""#).count(), 1);
    http.assert_sent_count(2);
    http.assert_sent(|request| request.url().contains("include_subgroups=true"));

    Ok(())
}

#[laravel::test]
async fn an_internal_url_is_cloned_from_with_the_token(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    for kind in ["gitlab", "gitea"] {
        let provider = provider(
            &user,
            kind,
            Some("https://acme.com/git"),
            &[("access_token", "t"), ("internal_url", "http://git.lan:3000")],
        )
        .await?;
        let internal = Some(RepositoryAuth::Token {
            url: "http://git.lan:3000/acme/shop.git".into(),
            token: "oauth2:t".into(),
        });

        for url in [
            "https://acme.com/git/acme/shop.git",
            "git@acme.com:acme/shop.git",
            "http://git.lan:3000/acme/shop.git",
        ] {
            assert_eq!(repository_auth(&provider, url), internal, "{kind} {url}");
        }
        assert_eq!(repository_auth(&provider, "http://acme.com/git/acme/shop.git"), None);
        assert_eq!(repository_auth(&provider, "https://evil.example.com/acme/shop"), None);
        provider.delete().await?;
    }

    Ok(())
}

const SECRET: &str = "hook-secret";

fn hmac_hex(secret: &str, body: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).unwrap();
    mac.update(body.as_bytes());
    mac.finalize().into_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn push_body(kind: &str, repo: &str, branch: &str) -> String {
    let reference = format!("refs/heads/{branch}");
    match kind {
        "gitlab" => json!({ "ref": reference, "after": "abc123", "project": { "web_url": repo } }),
        "bitbucket" => json!({
            "push": { "changes": [{ "new": { "type": "branch", "name": branch, "target": { "hash": "abc123" } } }] },
            "repository": { "links": { "html": { "href": repo } } },
        }),
        _ => json!({ "ref": reference, "after": "abc123", "repository": { "html_url": repo } }),
    }
    .to_string()
}

async fn deliver(app: &Application, path: &str, kind: &str, header: &str, body: &str, secret: &str) -> TestResponse {
    let signature = hmac_hex(secret, body);
    let (event_header, event, delivery_header, value) = match (kind, header) {
        ("github", _) => (
            "x-github-event",
            "push",
            "x-github-delivery",
            format!("sha256={signature}"),
        ),
        ("gitlab", _) => ("x-gitlab-event", "Push Hook", "x-gitlab-event-uuid", secret.to_string()),
        ("gitea", "x-gitea-signature") => ("x-gitea-event", "push", "x-gitea-delivery", signature),
        ("gitea", _) => (
            "x-gitea-event",
            "push",
            "x-gitea-delivery",
            format!("sha256={signature}"),
        ),
        _ => (
            "x-event-key",
            "repo:push",
            "x-request-uuid",
            format!("sha256={signature}"),
        ),
    };

    app.post(path)
        .header("content-type", "application/json")
        .header(event_header, event)
        .header(delivery_header, "delivery-1")
        .header(header, value)
        .body(body.to_string())
        .await
}

#[laravel::test]
async fn each_providers_signed_push_deploys_once_and_forgeries_are_refused(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.1",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "hooks",
        slug: "hooks",
        description: None::<String>,
    })
    .await?;
    let queue = laravel::queue::fake();
    let cases = [
        ("github", "x-hub-signature-256"),
        ("gitlab", "x-gitlab-token"),
        ("gitea", "x-gitea-signature"),
        ("gitea", "x-hub-signature-256"),
        ("bitbucket", "x-hub-signature"),
    ];

    for kind in KINDS {
        provider(&user, kind, None, &[("secret", SECRET)]).await?;
    }

    for (index, (kind, header)) in cases.into_iter().enumerate() {
        let repo = format!("https://git.example.com/acme/app{index}");
        let mut service = create!(Service {
            project_id: project.id,
            server_id: Some(server.id),
            name: format!("web{index}"),
            kind: ServiceKind::App,
            repo_url: Some(format!("{repo}.git")),
            branch: "main",
            port: 3000,
        })
        .await?;
        update!(service { auto_deploy: true }).await?;
        let body = push_body(kind, &repo, "main");
        let path = format!("/webhooks/{kind}");

        deliver(&app, &path, kind, header, &body, "guess")
            .await
            .assert_status(401);
        app.post(path.as_str()).body(body.clone()).await.assert_status(401);
        deliver(&app, &path, kind, header, &push_body(kind, &repo, "other"), SECRET)
            .await
            .assert_status(202);
        for path in [path.clone(), format!("/api{path}")] {
            deliver(&app, &path, kind, header, &body, SECRET)
                .await
                .assert_status(202);
        }

        let deployments = Deployment::query()
            .filter(Deployment::service_id.eq(service.id))
            .get()
            .await?;
        assert_eq!(deployments.len(), 1, "{kind} {header}");
        assert_eq!(deployments[0].commit_sha.as_deref(), Some("abc123"));
    }

    queue.assert_pushed_times::<DeployService>(cases.len());
    Ok(())
}

#[laravel::test]
async fn a_github_app_installed_nowhere_fails_the_probe(_app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with("api.github.com/app/installations*", json!([]))
        .with("api.github.com/app", json!({ "id": 7 }));
    let key = include_str!("support/github_app_test_key.pem");

    let error = probe_provider("github", None, &config(&[("app_id", "7"), ("private_key", key)]))
        .await
        .unwrap_err();

    assert!(error.contains("Install the GitHub App"), "{error}");

    Ok(())
}

#[laravel::test]
async fn a_repository_scoped_bitbucket_token_passes_the_probe(_app: Application) -> laravel::Result<()> {
    let _http = client::fake()
        .with("api.bitbucket.org/2.0/user", 403)
        .with("api.bitbucket.org/2.0/repositories/acme*", json!({ "values": [] }));

    probe_provider("bitbucket", None, &config(&credentials("bitbucket", "good")))
        .await
        .unwrap();

    Ok(())
}

#[laravel::test]
async fn a_gitlab_push_deploys_a_service_tracking_its_ssh_address(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    provider(&user, "gitlab", None, &[("secret", SECRET)]).await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.1",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "hooks",
        slug: "hooks",
        description: None::<String>,
    })
    .await?;
    let mut service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        kind: ServiceKind::App,
        repo_url: Some("ssh://git@ssh.acme.com:2222/acme/shop.git"),
        branch: "main",
        port: 3000,
    })
    .await?;
    update!(service { auto_deploy: true }).await?;
    let queue = laravel::queue::fake();
    let body = json!({ "ref": "refs/heads/main", "after": "abc123", "project": {
        "web_url": "https://git.acme.com/acme/shop",
        "git_http_url": "https://git.acme.com/acme/shop.git",
        "git_ssh_url": "ssh://git@ssh.acme.com:2222/acme/shop.git",
    }})
    .to_string();

    deliver(&app, "/webhooks/gitlab", "gitlab", "x-gitlab-token", &body, SECRET)
        .await
        .assert_status(202);

    queue.assert_pushed_times::<DeployService>(1);
    Ok(())
}

#[laravel::test]
async fn pushes_match_a_repository_by_its_public_or_internal_address(app: Application) -> laravel::Result<()> {
    let _queue = laravel::queue::fake();
    let public = "https://git.acme.com/acme/shop";
    let internal = "http://git.lan/acme/shop";
    let user = User::factory().create().await?;
    let provider = provider(
        &user,
        "gitea",
        Some("https://git.acme.com"),
        &[("secret", SECRET), ("internal_url", "http://git.lan")],
    )
    .await?;

    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.1",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "internal",
        slug: "internal",
        description: None::<String>,
    })
    .await?;

    for (index, (tracked, pushed)) in [(internal, public), (public, internal)].into_iter().enumerate() {
        let mut service = create!(Service {
            project_id: project.id,
            server_id: Some(server.id),
            name: format!("web{index}"),
            kind: ServiceKind::App,
            repo_url: Some(format!("{tracked}.git")),
            branch: "main",
            port: 3000,
        })
        .await?;
        update!(service {
            auto_deploy: true,
            git_provider_id: Some(provider.id),
        })
        .await?;

        let body = push_body("gitea", pushed, "main");
        deliver(&app, "/webhooks/gitea", "gitea", "x-gitea-signature", &body, SECRET)
            .await
            .assert_status(202);
        let deployments = Deployment::query()
            .filter(Deployment::service_id.eq(service.id))
            .get()
            .await?;
        assert_eq!(deployments.len(), 1, "{tracked} <- {pushed}");
        service.delete().await?;
    }

    Ok(())
}
