use std::collections::BTreeMap;

use app::models::{GitProvider, Registry, User, VaultProvider};
use app::services::git::probe_provider;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn spawn_http_server(status_line: &'static str, body: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf).await;
            let resp = format!(
                "HTTP/1.1 {status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(resp.as_bytes()).await;
            let _ = stream.shutdown().await;
        }
    });

    format!("http://{addr}")
}

#[laravel::test]
async fn raw_and_saved_connection_probes_work(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Probe Tester",
        email: "probe@example.com",
        password: "password123",
    })
    .await?;

    let ok_server = spawn_http_server("200 OK", r#"{"version":"1.22.0"}"#).await;
    let fail_server = spawn_http_server("500 Internal Server Error", r#"{"error":"down"}"#).await;

    // 1. Vault test_raw + test_saved (HashiCorp)
    app.post("/vault-providers/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "provider_type": "HASHICORP",
            "api_url": ok_server,
            "auth_token": "hvs.test",
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    app.post("/vault-providers")
        .acting_as(&user)
        .form([
            ("name", "local-vault"),
            ("provider_type", "HASHICORP"),
            ("api_url", &ok_server),
            ("auth_token", "hvs.test"),
        ])
        .await
        .assert_redirect_to("/vault-providers");

    let vault = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    app.post(format!("/vault-providers/{}/test", vault.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("ok", true);
    let updated_vault = VaultProvider::find(vault.id).await?.unwrap();
    assert_eq!(updated_vault.last_test_status.as_deref(), Some("succeeded"));

    // 2. Registry test_raw + test_saved (OCI /v2/)
    app.post("/registries/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "registry_url": ok_server,
            "username": "admin",
            "password": "secret",
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    app.post("/registries")
        .acting_as(&user)
        .form([
            ("name", "local-reg"),
            ("registry_url", &ok_server),
            ("username", "admin"),
            ("password", "secret"),
        ])
        .await
        .assert_redirect_to("/registries");

    let reg = Registry::query()
        .filter(Registry::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    app.post(format!("/registries/{}/test", reg.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("ok", true);
    let updated_reg = Registry::find(reg.id).await?.unwrap();
    assert_eq!(updated_reg.last_test_status.as_deref(), Some("succeeded"));

    // 3. GitProvider test_raw + test_saved (GitLab + Gitea + failure persistence)
    app.post("/git-providers/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "provider_type": "gitlab",
            "url": ok_server,
            "config_json": r#"{"access_token":"glpat-123"}"#,
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    app.post("/git-providers/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "provider_type": "gitea",
            "url": fail_server,
            "config_json": r#"{"access_token":"gt-123"}"#,
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", false);

    app.post("/git-providers")
        .acting_as(&user)
        .form([
            ("name", "local-gitea"),
            ("provider_type", "gitea"),
            ("url", &ok_server),
            ("config_json", r#"{"access_token":"gt-123"}"#),
        ])
        .await
        .assert_redirect_to("/git-providers");

    let gp = GitProvider::query()
        .filter(GitProvider::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();
    app.post(format!("/git-providers/{}/test", gp.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("ok", true);
    let updated_gp = GitProvider::find(gp.id).await?.unwrap();
    assert_eq!(updated_gp.last_test_status.as_deref(), Some("succeeded"));

    Ok(())
}

fn config(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn basic(credentials: &str) -> String {
    format!("Basic {}", STANDARD.encode(credentials))
}

type ProbeCase<'a> = (&'a str, Option<&'a str>, &'a [(&'a str, &'a str)], &'a str, String);

const APP_KEY: &str = include_str!("support/github_app_test_key.pem");

#[laravel::test]
async fn each_credential_is_sent_to_an_authenticated_endpoint(_app: Application) -> laravel::Result<()> {
    let cases: [ProbeCase; 10] = [
        (
            "github",
            None,
            &[("access_token", "ghp")],
            "https://api.github.com/user",
            "Bearer ghp".into(),
        ),
        (
            "github",
            Some("https://git.acme.com/"),
            &[("access_token", "ghp")],
            "https://git.acme.com/api/v3/user",
            "Bearer ghp".into(),
        ),
        (
            "github",
            Some("https://acme.ghe.com"),
            &[("access_token", "ghp")],
            "https://api.acme.ghe.com/user",
            "Bearer ghp".into(),
        ),
        (
            "gitlab",
            None,
            &[("access_token", "glpat")],
            "https://gitlab.com/api/v4/user",
            "Bearer glpat".into(),
        ),
        (
            "gitlab",
            Some("git.acme.com/gitlab/"),
            &[("access_token", " glpat ")],
            "https://git.acme.com/gitlab/api/v4/user",
            "Bearer glpat".into(),
        ),
        (
            "gitea",
            None,
            &[("access_token", "gt")],
            "https://gitea.com/api/v1/user",
            "token gt".into(),
        ),
        (
            "bitbucket",
            None,
            &[("api_token", "bbt")],
            "https://api.bitbucket.org/2.0/user",
            "Bearer bbt".into(),
        ),
        (
            "bitbucket",
            None,
            &[("username", "me@acme.com"), ("api_token", "bbt")],
            "https://api.bitbucket.org/2.0/user",
            basic("me@acme.com:bbt"),
        ),
        (
            "bitbucket",
            None,
            &[("username", "me"), ("app_password", "pw")],
            "https://api.bitbucket.org/2.0/user",
            basic("me:pw"),
        ),
        (
            "bitbucket",
            None,
            &[("access_token", ""), ("username", ""), ("api_token", "bbt")],
            "https://api.bitbucket.org/2.0/user",
            "Bearer bbt".into(),
        ),
    ];

    for (kind, url, pairs, expected_url, authorization) in cases {
        let http = client::fake();
        probe_provider(kind, url, &config(pairs)).await.expect(expected_url);
        http.assert_sent(|request| {
            request.url() == expected_url && request.has_header("authorization", authorization.as_str())
        });
        http.assert_sent_count(1);
    }

    Ok(())
}

#[laravel::test]
async fn rejected_credentials_fail_the_probe(_app: Application) -> laravel::Result<()> {
    for status in [401, 403, 500] {
        let _http = client::fake().with("*", status);
        for (kind, pairs) in [
            ("github", &[("access_token", "bad")][..]),
            ("github", &[("app_id", "7"), ("private_key", APP_KEY)]),
            ("gitlab", &[("access_token", "bad")]),
            ("gitea", &[("access_token", "bad")]),
            ("bitbucket", &[("api_token", "bad")]),
            ("bitbucket", &[("username", "me"), ("app_password", "bad")]),
        ] {
            let error = probe_provider(kind, None, &config(pairs)).await.unwrap_err();
            assert!(error.contains(&status.to_string()), "{kind}: {error}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn missing_or_unusable_credentials_fail_without_a_request(_app: Application) -> laravel::Result<()> {
    let http = client::fake();

    for (kind, url, pairs) in [
        ("github", None, &[][..]),
        ("github", None, &[("app_id", "7")]),
        ("github", None, &[("client_id", "id"), ("client_secret", "s")]),
        ("github", None, &[("app_id", "7"), ("private_key", "not a key")]),
        ("github", Some("https://127.0.0.1"), &[("access_token", "t")]),
        ("gitlab", None, &[]),
        ("gitlab", None, &[("client_id", "id"), ("client_secret", "s")]),
        ("gitea", None, &[("access_token", "  ")]),
        ("bitbucket", None, &[("username", "me")]),
        ("bitbucket", None, &[("app_password", "pw")]),
        ("svn", None, &[("access_token", "t")]),
    ] {
        assert!(
            probe_provider(kind, url, &config(pairs)).await.is_err(),
            "{kind} {pairs:?}"
        );
    }
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn a_github_app_probe_signs_in_and_checks_its_installation(_app: Application) -> laravel::Result<()> {
    let app_config = config(&[("app_id", "7"), ("private_key", APP_KEY), ("installation_id", "42")]);
    let http = client::fake()
        .with(
            "git.acme.com/api/v3/app/installations/42/access_tokens",
            json!({ "token": "ghs" }),
        )
        .with("git.acme.com/api/v3/app", json!({ "id": 7 }));

    probe_provider("github", Some("https://git.acme.com"), &app_config)
        .await
        .expect("app credentials are valid");
    http.assert_sent(|request| request.url() == "https://git.acme.com/api/v3/app");
    http.assert_sent_count(2);

    let _http = client::fake()
        .with("api.github.com/app/installations/42/access_tokens", 404)
        .with("api.github.com/app", json!({ "id": 7 }));
    assert!(probe_provider("github", None, &app_config).await.is_err());

    Ok(())
}

#[laravel::test]
async fn a_bitbucket_access_token_is_checked_against_its_workspace(_app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("api.bitbucket.org/2.0/user", 403)
        .with("api.bitbucket.org/2.0/repositories/acme*", json!({ "values": [] }));

    probe_provider("bitbucket", None, &config(&[("api_token", "t"), ("workspace", "acme")]))
        .await
        .expect("workspace is readable");
    http.assert_sent_count(2);

    Ok(())
}

#[laravel::test]
async fn self_hosted_gitlab_and_gitea_accept_only_the_right_token(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    for (route, authorization) in [("/api/v4/user", "Bearer good"), ("/api/v1/user", "token good")] {
        Mock::given(method("GET"))
            .and(path(route))
            .and(header("authorization", authorization))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    for kind in ["gitlab", "gitea"] {
        let url = server.uri();
        assert!(
            probe_provider(kind, Some(&url), &config(&[("access_token", "good")]))
                .await
                .is_ok()
        );
        assert!(
            probe_provider(kind, Some(&url), &config(&[("access_token", "bad")]))
                .await
                .is_err()
        );
    }

    Ok(())
}
