use app::models::{AuditLog, GitProvider, Project, Service, ServiceKind, SshKey, User};
use app::services::deploy::{RepositoryAuth, clone_auth};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn user_can_manage_git_providers(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Git Tester",
        email: "git@example.com",
        password: "password123",
    })
    .await?;

    let index_res = app.get("/git-providers").acting_as(&user).await;
    index_res.assert_ok();

    let store_res = app
        .post("/git-providers")
        .acting_as(&user)
        .form([
            ("name", "my-github"),
            ("provider_type", "github"),
            ("url", "https://github.com"),
            ("config_json", r#"{"access_token":"ghp_secret123","app_name":"my-app"}"#),
        ])
        .await;
    store_res.assert_redirect_to("/git-providers");

    let provider = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first()
        .await?
        .expect("git provider should exist");

    assert_eq!(provider.name, "my-github");
    assert_eq!(provider.provider_type, "github");
    assert!(provider.configured);
    assert_eq!(
        provider.config_json.get("access_token").map(String::as_str),
        Some("ghp_secret123")
    );

    let update_res = app
        .patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .form([
            ("name", "my-github-v2"),
            ("provider_type", "github"),
            ("url", "https://github.com"),
            ("config_json", r#"{"access_token":"","app_name":"my-app-v2"}"#),
        ])
        .await;
    update_res.assert_redirect_to("/git-providers");

    let updated = GitProvider::find(provider.id).await?.unwrap();
    assert_eq!(updated.name, "my-github-v2");
    assert_eq!(
        updated.config_json.get("access_token").map(String::as_str),
        Some("ghp_secret123")
    );
    assert_eq!(
        updated.config_json.get("app_name").map(String::as_str),
        Some("my-app-v2")
    );

    let delete_res = app
        .delete(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .await;
    delete_res.assert_redirect_to("/git-providers");

    assert!(GitProvider::find(provider.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_manifest_callback_requires_the_sessions_state(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let http = client::fake().with(
        "*",
        client::response()
            .status(201)
            .json(json!({ "id": 7, "name": "my-app" })),
    );
    let callback = "/git-providers/github/manifest/callback?code=abc123";

    for (session_state, query) in [
        (None, "state=s1"),
        (Some("s1"), "state=other"),
        (Some("s1"), ""),
        (Some("s1"), "state=s1&gh=http://github.com"),
        (Some("s1"), "state=s1&gh=https://127.0.0.1"),
        (Some("s1"), "state=s1&gh=https://user@evil.example.com"),
    ] {
        app.get(format!("{callback}&{query}"))
            .acting_as(&user)
            .with_session(json!({ "github_manifest_state": session_state }))
            .await
            .assert_redirect_to("/git-providers");
    }
    http.assert_nothing_sent();
    app.assert_database_count("git_providers", 0).await;

    app.get(format!("{callback}&state=s1"))
        .acting_as(&user)
        .with_session(json!({ "github_manifest_state": "s1" }))
        .await
        .assert_session_missing("github_manifest_state");
    app.assert_database_count("git_providers", 1).await;

    Ok(())
}

#[laravel::test]
async fn patching_a_git_provider_keeps_the_fields_left_out(app: Application) -> laravel::Result<()> {
    let user = laravel::model::create!(User {
        name: "Partial",
        email: "partial-git@example.com",
        password: "password123",
    })
    .await?;
    let config = std::collections::BTreeMap::from([("access_token".to_string(), "token".to_string())]);
    let provider = laravel::model::create!(GitProvider {
        user_id: user.id,
        name: "gitea",
        provider_type: "gitea",
        url: Some("https://git.example.com"),
        config_json: &config,
        configured: true,
    })
    .await?;

    app.patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .json(serde_json::json!({ "name": "renamed" }))
        .await
        .assert_redirect_to("/git-providers");

    let updated = GitProvider::find_or_fail(provider.id).await?;
    assert_eq!(updated.name, "renamed");
    assert_eq!(updated.url.as_deref(), Some("https://git.example.com"));
    assert_eq!(*updated.config_json, config);
    assert!(updated.configured);

    Ok(())
}

async fn github_provider(user: &User, config: &[(&str, &str)]) -> laravel::Result<GitProvider> {
    let config: std::collections::BTreeMap<String, String> =
        config.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();

    create!(GitProvider {
        user_id: user.id,
        name: "github",
        provider_type: "github",
        url: Some("https://github.com"),
        config_json: &config,
        configured: true,
    })
    .await
}

fn repository() -> serde_json::Value {
    json!({
        "full_name": "acme/web",
        "clone_url": "https://github.com/acme/web.git",
        "default_branch": "trunk",
        "private": true,
        "owner": { "avatar_url": "https://avatars.example/acme.png" },
    })
}

#[laravel::test]
async fn repos_and_branches_are_listed_with_the_stored_token(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let provider = github_provider(&user, &[("access_token", "ghp_token")]).await?;
    let http = client::fake()
        .with("api.github.com/user/repos*", json!([repository()]))
        .with("api.github.com/repos/acme/web/branches*", json!([{ "name": "trunk" }]));

    app.get(format!("/git-providers/{}/repos", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("acme/web")
        .assert_see("https://avatars.example/acme.png")
        .assert_dont_see("ghp_token");
    app.get(format!("/git-providers/{}/branches?repo=acme/web", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("trunk");

    http.assert_sent(|request| request.has_header("authorization", "Bearer ghp_token"));

    Ok(())
}

#[laravel::test]
async fn a_github_app_lists_repos_through_its_installations(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let key = include_str!("support/github_app_test_key.pem");
    let provider = github_provider(&user, &[("app_id", "7"), ("private_key", key)]).await?;
    let http = client::fake()
        .with(
            "api.github.com/app/installations/42/access_tokens",
            json!({ "token": "ghs_install" }),
        )
        .with("api.github.com/app/installations*", json!([{ "id": 42 }]))
        .with(
            "api.github.com/installation/repositories*",
            json!({ "repositories": [repository()] }),
        );

    app.get(format!("/git-providers/{}/repos", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("acme/web");

    http.assert_sent(|request| request.has_header("authorization", "Bearer ghs_install"));

    Ok(())
}

#[laravel::test]
async fn listing_reports_failures_and_refuses_other_users(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let provider = github_provider(&user, &[("access_token", "ghp_token")]).await?;
    let http = client::fake().with("*", 401);

    app.get(format!("/git-providers/{}/repos", provider.id))
        .acting_as(&stranger)
        .await
        .assert_forbidden();
    app.get(format!("/git-providers/{}/branches?repo=../../user", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("owner/name");
    http.assert_nothing_sent();

    app.get(format!("/git-providers/{}/repos", provider.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("HTTP 401");

    Ok(())
}

#[laravel::test]
async fn a_provider_is_connected_only_with_credentials_it_can_use(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (index, (kind, config, expected)) in [
        ("github", r#"{"access_token":"t"}"#, true),
        ("github", r#"{"app_id":"7","private_key":"k"}"#, true),
        ("github", r#"{"app_id":"7","client_id":"i","client_secret":"s"}"#, false),
        ("gitlab", r#"{"access_token":"t"}"#, true),
        ("gitlab", r#"{"client_id":"i","client_secret":"s"}"#, false),
        ("gitea", r#"{"access_token":"t"}"#, true),
        ("gitea", r#"{"client_id":"i","client_secret":"s"}"#, false),
        ("bitbucket", r#"{"api_token":"t"}"#, true),
        ("bitbucket", r#"{"username":"me","app_password":"p"}"#, true),
        ("bitbucket", r#"{"app_password":"p"}"#, false),
        ("bitbucket", r#"{"email":"me@acme.com","app_password":"p"}"#, false),
        ("bitbucket", r#"{"username":"me@acme.com","app_password":"p"}"#, false),
        ("bitbucket", r#"{"username":"me","workspace":"w"}"#, false),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("provider-{index}");
        app.post("/git-providers")
            .acting_as(&user)
            .form([
                ("name", name.as_str()),
                ("provider_type", kind),
                ("config_json", config),
            ])
            .await
            .assert_redirect_to("/git-providers");

        let provider = GitProvider::query()
            .filter(GitProvider::name.eq(name.as_str()))
            .first()
            .await?
            .expect("stored");
        assert_eq!(provider.configured, expected, "{kind} {config}");
    }

    app.get("/git-providers")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_dont_see("config_json");

    Ok(())
}

#[laravel::test]
async fn a_new_manifest_app_is_sent_to_be_installed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake().with(
        "*",
        client::response()
            .status(201)
            .json(json!({ "id": 7, "name": "My App", "slug": "my-app" })),
    );

    // The second App's name is already taken, which must not lose its credentials.
    for _ in 0..2 {
        app.get("/git-providers/github/manifest/callback?code=abc123&state=s1")
            .acting_as(&user)
            .with_session(json!({ "github_manifest_state": "s1" }))
            .await
            .assert_redirect_to("https://github.com/apps/my-app/installations/new");
    }
    app.assert_database_count("git_providers", 2).await;

    Ok(())
}

async fn ssh_key(user: &User, name: &str) -> laravel::Result<SshKey> {
    create!(SshKey {
        user_id: user.id,
        name: name,
        public_key: "ssh-ed25519 AAAA",
        private_key_encrypted: format!("PRIVATE-{name}"),
        fingerprint: Some(format!("SHA256:{name}")),
    })
    .await
}

#[laravel::test]
async fn a_managed_ssh_key_can_be_linked_cloned_with_and_cleared(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let key = ssh_key(&user, "deploy").await?;
    let remote = "git@github.com:acme/web.git";

    app.post("/git-providers")
        .acting_as(&user)
        .json(json!({ "name": "github", "provider_type": "github", "ssh_key_id": key.id }))
        .await
        .assert_redirect_to("/git-providers");
    let provider = GitProvider::query().first_or_fail().await?;
    assert_eq!(provider.ssh_key_id, Some(key.id));
    assert_eq!(
        clone_auth(&provider, remote).await,
        Ok(Some(RepositoryAuth::SshKey {
            provider_id: provider.id,
            key: "PRIVATE-deploy".into()
        }))
    );
    assert_eq!(clone_auth(&provider, "https://github.com/acme/web.git").await, Ok(None));

    app.get("/git-providers")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_see("SHA256:deploy")
        .assert_dont_see("PRIVATE-");

    let url = format!("/git-providers/{}", provider.id);
    app.patch(url.as_str())
        .acting_as(&user)
        .json(json!({ "name": "renamed" }))
        .await;
    assert_eq!(GitProvider::find_or_fail(provider.id).await?.ssh_key_id, Some(key.id));

    app.patch(url.as_str())
        .acting_as(&user)
        .json(json!({ "ssh_key_id": null }))
        .await
        .assert_redirect_to("/git-providers");
    let cleared = GitProvider::find_or_fail(provider.id).await?;
    assert_eq!(cleared.ssh_key_id, None);
    assert_eq!(clone_auth(&cleared, remote).await, Ok(None));

    Ok(())
}

#[laravel::test]
async fn another_users_ssh_key_cannot_be_linked(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let theirs = ssh_key(&stranger, "theirs").await?;

    app.post("/git-providers")
        .acting_as(&user)
        .json(json!({ "name": "github", "ssh_key_id": theirs.id }))
        .await
        .assert_forbidden();
    app.assert_database_count("git_providers", 0).await;

    let mut provider = github_provider(&user, &[]).await?;
    app.patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .json(json!({ "ssh_key_id": theirs.id }))
        .await
        .assert_forbidden();
    assert_eq!(GitProvider::find_or_fail(provider.id).await?.ssh_key_id, None);

    provider.ssh_key_id = Some(theirs.id);
    assert!(clone_auth(&provider, "git@github.com:acme/web.git").await.is_err());

    Ok(())
}

#[laravel::test]
async fn a_pasted_key_works_until_a_managed_key_replaces_it(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let provider = github_provider(&user, &[("ssh_private_key", "LEGACY")]).await?;
    let remote = "git@github.com:acme/web.git";
    let auth = |key: &str| {
        Ok(Some(RepositoryAuth::SshKey {
            provider_id: provider.id,
            key: key.into(),
        }))
    };
    assert_eq!(clone_auth(&provider, remote).await, auth("LEGACY"));

    let key = ssh_key(&user, "managed").await?;
    app.patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .json(json!({ "ssh_key_id": key.id }))
        .await
        .assert_redirect_to("/git-providers");
    let updated = GitProvider::find_or_fail(provider.id).await?;
    assert!(!updated.config_json.contains_key("ssh_private_key"));
    assert_eq!(clone_auth(&updated, remote).await, auth("PRIVATE-managed"));

    Ok(())
}

#[laravel::test]
async fn the_create_form_payload_saves_every_kind_and_reports_a_taken_name(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Form Tester",
        email: "form@example.com",
        password: "password123",
    })
    .await?;

    for (kind, url) in [
        ("bitbucket", "https://bitbucket.org"),
        ("github", "https://github.com"),
        ("gitlab", "https://gitlab.com"),
        ("gitea", "https://gitea.com"),
    ] {
        app.post("/git-providers")
            .acting_as(&user)
            .json(serde_json::json!({
                "name": kind,
                "provider_type": kind,
                "url": url,
                "config_json": "{}",
                "ssh_key_id": null,
            }))
            .await
            .assert_redirect_to("/git-providers")
            .assert_valid(&[]);
    }

    app.post("/git-providers")
        .acting_as(&user)
        .json(serde_json::json!({ "name": "gitea", "provider_type": "bitbucket", "config_json": "{}" }))
        .await
        .assert_invalid(&["name"]);

    assert_eq!(
        GitProvider::query()
            .filter(GitProvider::user_id.eq(user.id))
            .count()
            .await?,
        4
    );

    Ok(())
}

#[laravel::test]
async fn a_provider_a_service_uses_is_not_deleted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/git-providers")
        .acting_as(&user)
        .form([("name", "in-use"), ("provider_type", "gitea")])
        .await
        .assert_redirect_to("/git-providers");
    let provider = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "shop",
        slug: "shop",
    })
    .await?;
    create!(Service {
        project_id: project.id,
        name: "web",
        kind: ServiceKind::App,
        branch: "main",
        port: 3000,
        git_provider_id: Some(provider.id),
    })
    .await?;

    app.delete(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/git-providers");

    assert!(GitProvider::find(provider.id).await?.is_some());
    Ok(())
}

#[laravel::test]
async fn git_provider_changes_are_audited(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/git-providers")
        .acting_as(&user)
        .form([("name", "audited"), ("provider_type", "github")])
        .await;
    let provider = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    app.patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .form([("name", "audited-2")])
        .await;
    app.delete(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .await;

    let actions: Vec<String> = AuditLog::query()
        .filter(AuditLog::user_id.eq(user.id) & AuditLog::resource_type.eq("git_provider"))
        .order_by(AuditLog::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|log| log.action)
        .collect();
    assert_eq!(
        actions,
        ["git_provider.created", "git_provider.updated", "git_provider.deleted"]
    );
    Ok(())
}

#[laravel::test]
async fn a_github_providers_installation_and_token_can_be_edited(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/git-providers")
        .acting_as(&user)
        .form([
            ("name", "gh"),
            ("provider_type", "github"),
            ("config_json", r#"{"app_id":"1","private_key":"pem"}"#),
        ])
        .await;
    let provider = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first_or_fail()
        .await?;

    app.patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .form([(
            "config_json",
            r#"{"installation_id":"42","access_token":"github_pat_abc"}"#,
        )])
        .await
        .assert_redirect_to("/git-providers");

    app.get("/git-providers")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_dont_see("github_pat_abc")
        .assert_inertia()
        .equals("providers.0.installation_id", "42");
    let saved = GitProvider::find_or_fail(provider.id).await?;
    assert_eq!(
        saved.config_json.get("access_token").map(String::as_str),
        Some("github_pat_abc")
    );
    Ok(())
}

#[laravel::test]
async fn the_first_profile_fetch_renames_a_github_provider_to_the_login(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let provider = github_provider(&user, &[("access_token", "ghp_token")]).await?;
    let _http = client::fake().with(
        "api.github.com/user*",
        json!({ "login": "octocat", "avatar_url": "https://a/1.png", "html_url": "https://github.com/octocat", "type": "User" }),
    );

    app.post(format!("/git-providers/{}/test", provider.id))
        .acting_as(&user)
        .await
        .assert_ok();

    let saved = GitProvider::find_or_fail(provider.id).await?;
    assert_eq!(saved.name, "octocat");
    assert_eq!(
        saved.config_json.get("account_login").map(String::as_str),
        Some("octocat")
    );

    app.patch(format!("/git-providers/{}", provider.id))
        .acting_as(&user)
        .form([("name", "work")])
        .await;
    app.post(format!("/git-providers/{}/test", provider.id))
        .acting_as(&user)
        .await
        .assert_ok();
    assert_eq!(GitProvider::find_or_fail(provider.id).await?.name, "work");

    Ok(())
}

#[laravel::test]
async fn connecting_a_github_token_names_the_provider_after_the_profile(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake().with("api.github.com/user*", json!({ "login": "octocat" }));

    app.post("/git-providers")
        .acting_as(&user)
        .form([
            ("name", "GitHub"),
            ("provider_type", "github"),
            ("config_json", r#"{"access_token":"ghp_token"}"#),
        ])
        .await;

    let saved = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert_eq!(saved.name, "octocat");
    Ok(())
}

#[laravel::test]
async fn a_blank_name_defaults_to_the_provider_label(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for _ in 0..2 {
        app.post("/git-providers")
            .acting_as(&user)
            .json(json!({ "name": "", "provider_type": "gitlab", "config_json": "{}" }))
            .await
            .assert_redirect_to("/git-providers");
    }

    let names: Vec<String> = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .order_by(GitProvider::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|provider| provider.name)
        .collect();
    assert_eq!(names, ["GitLab", "GitLab 2"]);
    Ok(())
}

#[laravel::test]
async fn a_blank_name_is_replaced_by_the_token_owners_login(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake().with("api.github.com/user*", json!({ "login": "octocat" }));

    app.post("/git-providers")
        .acting_as(&user)
        .json(json!({
            "provider_type": "github",
            "config_json": r#"{"access_token":"ghp_token"}"#,
        }))
        .await
        .assert_redirect_to("/git-providers");

    let saved = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert_eq!(saved.name, "octocat");
    Ok(())
}

#[laravel::test]
async fn the_manifest_callback_stores_the_app_owner_and_names_the_provider_after_it(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = client::fake().with(
        "*",
        client::response().status(201).json(json!({
            "id": 7,
            "name": "My App",
            "slug": "my-app",
            "owner": {
                "login": "octo-org",
                "avatar_url": "https://avatars.example/octo.png",
                "html_url": "https://github.com/octo-org",
                "type": "Organization",
            },
        })),
    );

    app.get("/git-providers/github/manifest/callback?code=abc123&state=s1")
        .acting_as(&user)
        .with_session(json!({ "github_manifest_state": "s1" }))
        .await;

    let saved = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert_eq!(saved.name, "octo-org");
    assert_eq!(
        saved.config_json.get("account_login").map(String::as_str),
        Some("octo-org")
    );
    assert_eq!(
        saved.config_json.get("account_type").map(String::as_str),
        Some("Organization")
    );
    assert_eq!(
        saved.config_json.get("account_url").map(String::as_str),
        Some("https://github.com/octo-org")
    );
    assert!(saved.config_json.contains_key("account_avatar_url"));
    Ok(())
}
