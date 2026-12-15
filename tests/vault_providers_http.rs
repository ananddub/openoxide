//! Each secret store against a mock of its HTTP API: authentication, connection test, resolution.

use app::models::{User, VaultProvider};
use app::services::vault::{Connection, resolve_references, test_connection};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use wiremock::matchers::{body_json, body_string_contains, header, header_regex, method, path, query_param};
use wiremock::{Mock, MockBuilder, MockServer, ResponseTemplate};

struct Stored {
    provider_type: &'static str,
    token: &'static str,
    config: String,
}

impl Stored {
    fn new(provider_type: &'static str, token: &'static str, config: Value) -> Self {
        Self {
            provider_type,
            token,
            config: config.to_string(),
        }
    }

    async fn connect(&self) -> Result<String, String> {
        test_connection(&Connection {
            provider_type: self.provider_type,
            api_url: None,
            auth_token: self.token,
            namespace: None,
            config_json: Some(&self.config),
        })
        .await
    }

    /// Saves the provider as `store` for a new user and resolves each reference against it.
    async fn resolve(&self, references: &[&str]) -> Result<Vec<String>, String> {
        let user = create!(User {
            name: "Vault Owner",
            email: &format!("{}@example.com", self.provider_type.to_lowercase()),
            password: "password123",
        })
        .await
        .map_err(|e| e.to_string())?;
        create!(VaultProvider {
            user_id: user.id,
            name: "store",
            provider_type: self.provider_type,
            api_url: None::<String>,
            auth_token: self.token,
            namespace: None::<String>,
            config_json: Some(self.config.as_str()),
        })
        .await
        .map_err(|e| e.to_string())?;
        let env = references
            .iter()
            .enumerate()
            .map(|(index, reference)| format!("K{index}=${{{{vault.store.{reference}}}}}"))
            .collect::<Vec<_>>()
            .join("\n");
        let (_, secrets) = resolve_references(user.id, &env, false).await?;
        Ok(secrets)
    }
}

async fn serve(server: &MockServer, mock: MockBuilder, body: Value, times: u64) {
    mock.respond_with(ResponseTemplate::new(200).set_body_json(body))
        .expect(times)
        .mount(server)
        .await;
}

#[laravel::test]
async fn doppler(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let download = Mock::given(method("GET"))
        .and(path("/v3/configs/config/secrets/download"))
        .and(header("authorization", "Bearer dp.st.token"))
        .and(query_param("format", "json"))
        .and(query_param("project", "api"))
        .and(query_param("config", "prd"));
    // Once for the connection test, once for both references.
    serve(&server, download, json!({"API_KEY": "k-1", "DB": "d-2"}), 2).await;
    let store = Stored::new(
        "DOPPLER",
        "dp.st.token",
        json!({"apiUrl": server.uri(), "project": "api", "config": "prd"}),
    );

    assert_eq!(store.connect().await.unwrap(), "Connected to DOPPLER.");
    assert_eq!(store.resolve(&["API_KEY", "DB"]).await.unwrap(), ["k-1", "d-2"]);

    Ok(())
}

#[laravel::test]
async fn infisical(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let login = Mock::given(method("POST"))
        .and(path("/api/v1/auth/universal-auth/login"))
        .and(body_json(json!({"clientId": "cid", "clientSecret": "csecret"})));
    serve(&server, login, json!({"accessToken": "at"}), 2).await;
    let listing = |folder: &'static str| {
        Mock::given(method("GET"))
            .and(path("/api/v3/secrets/raw"))
            .and(header("authorization", "Bearer at"))
            .and(query_param("workspaceId", "p1"))
            .and(query_param("environment", "prod"))
            .and(query_param("include_imports", "true"))
            .and(query_param("secretPath", folder))
    };
    serve(
        &server,
        listing("/app"),
        json!({
            "secrets": [{"secretKey": "DSN", "secretValue": "local"}],
            "imports": [{"secrets": [
                {"secretKey": "DSN", "secretValue": "imported"},
                {"secretKey": "SHARED", "secretValue": "from-import"},
            ]}],
        }),
        2,
    )
    .await;
    serve(
        &server,
        listing("/app/web"),
        json!({"secrets": [{"secretKey": "PORT", "secretValue": "80"}]}),
        1,
    )
    .await;
    let store = Stored::new(
        "INFISICAL",
        "csecret",
        json!({"siteUrl": server.uri(), "clientId": "cid", "projectId": "p1",
               "environmentSlug": "prod", "secretPath": "/app"}),
    );

    store.connect().await.unwrap();
    let secrets = store.resolve(&["DSN", "SHARED", "web:PORT"]).await.unwrap();
    assert_eq!(secrets, ["local", "from-import", "80"]);

    Ok(())
}

/// Matches a Signature Version 4 request for `service`.
fn signed(service: &str, target: &str) -> MockBuilder {
    Mock::given(method("POST"))
        .and(path("/"))
        .and(header("x-amz-target", target))
        .and(header("content-type", "application/x-amz-json-1.1"))
        .and(header_regex("x-amz-date", r"^\d{8}T\d{6}Z$"))
        .and(header_regex(
            "authorization",
            &format!(
                r"^AWS4-HMAC-SHA256 Credential=AKID/\d{{8}}/eu-west-1/{service}/aws4_request, SignedHeaders=content-type;host;x-amz-date;x-amz-target, Signature=[0-9a-f]{{64}}$"
            ),
        ))
}

#[laravel::test]
async fn aws_secrets_manager(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let list = signed("secretsmanager", "secretsmanager.ListSecrets").and(body_json(json!({"MaxResults": 1})));
    serve(&server, list, json!({"SecretList": []}), 1).await;
    let value =
        signed("secretsmanager", "secretsmanager.GetSecretValue").and(body_json(json!({"SecretId": "prod/db"})));
    serve(
        &server,
        value,
        json!({"SecretString": r#"{"user":"u","port":5432}"#}),
        1,
    )
    .await;
    let store = Stored::new(
        "AWS",
        "aws-secret",
        json!({"region": "eu-west-1", "accessKeyId": "AKID", "endpoint": server.uri()}),
    );

    store.connect().await.unwrap();
    let secrets = store.resolve(&["prod/db:user", "prod/db:port"]).await.unwrap();
    assert_eq!(secrets, ["u", "5432"]);

    Ok(())
}

#[laravel::test]
async fn aws_parameter_store(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let describe = signed("ssm", "AmazonSSM.DescribeParameters").and(body_json(json!({
        "MaxResults": 1,
        "ParameterFilters": [{"Key": "Path", "Option": "Recursive", "Values": ["/app"]}],
    })));
    serve(&server, describe, json!({"Parameters": []}), 1).await;
    let get =
        signed("ssm", "AmazonSSM.GetParameter").and(body_json(json!({"Name": "/app/key", "WithDecryption": true})));
    serve(&server, get, json!({"Parameter": {"Value": "ssm-value"}}), 1).await;
    let store = Stored::new(
        "AWS_PARAMETER_STORE",
        "aws-secret",
        json!({"region": "eu-west-1", "accessKeyId": "AKID", "endpoint": server.uri(), "parameterPath": "/app/"}),
    );

    store.connect().await.unwrap();
    assert_eq!(store.resolve(&["/app/key"]).await.unwrap(), ["ssm-value"]);

    Ok(())
}

#[laravel::test]
async fn aws_parameter_store_resolves_relative_names_under_the_path_prefix(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    for name in ["/app/db/password", "/shared/key"] {
        let get = signed("ssm", "AmazonSSM.GetParameter").and(body_json(json!({"Name": name, "WithDecryption": true})));
        serve(&server, get, json!({"Parameter": {"Value": name}}), 1).await;
    }
    let store = Stored::new(
        "AWS_PARAMETER_STORE",
        "aws-secret",
        json!({"region": "eu-west-1", "accessKeyId": "AKID", "endpoint": server.uri(), "parameterPath": "app/"}),
    );

    assert_eq!(
        store.resolve(&["db/password", "/shared/key"]).await.unwrap(),
        ["/app/db/password", "/shared/key"]
    );

    Ok(())
}

#[laravel::test]
async fn azure_key_vault(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let login = Mock::given(method("POST"))
        .and(path("/tenant/oauth2/v2.0/token"))
        .and(body_string_contains("grant_type=client_credentials"))
        .and(body_string_contains("client_id=cid"))
        .and(body_string_contains("client_secret=az-secret"));
    serve(&server, login, json!({"access_token": "az-token"}), 2).await;
    let authorized = |route: &str| {
        Mock::given(method("GET"))
            .and(path(route.to_string()))
            .and(header("authorization", "Bearer az-token"))
            .and(query_param("api-version", "7.4"))
    };
    serve(&server, authorized("/secrets"), json!({"value": []}), 1).await;
    serve(&server, authorized("/secrets/db-pass"), json!({"value": "az-value"}), 1).await;
    let store = Stored::new(
        "AZURE",
        "az-secret",
        json!({"vaultUri": server.uri(), "tenantId": "tenant", "clientId": "cid", "authorityHost": server.uri()}),
    );

    store.connect().await.unwrap();
    assert_eq!(store.resolve(&["db-pass"]).await.unwrap(), ["az-value"]);

    Ok(())
}

#[laravel::test]
async fn scaleway(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let base = "/secret-manager/v1beta1/regions/nl-ams";
    let list = Mock::given(method("GET"))
        .and(path(format!("{base}/secrets")))
        .and(header("x-auth-token", "scw-secret"))
        .and(query_param("project_id", "p1"));
    serve(&server, list, json!({"secrets": []}), 1).await;
    let access = Mock::given(method("GET"))
        .and(path(format!("{base}/secrets-by-path/versions/latest_enabled/access")))
        .and(header("x-auth-token", "scw-secret"))
        .and(query_param("project_id", "p1"))
        .and(query_param("secret_name", "db"))
        .and(query_param("secret_path", "/team/app"));
    serve(
        &server,
        access,
        json!({"data": STANDARD.encode(r#"{"pw":"scw-value"}"#)}),
        1,
    )
    .await;
    let store = Stored::new(
        "SCALEWAY",
        "scw-secret",
        json!({"apiUrl": server.uri(), "region": "nl-ams", "projectId": "p1"}),
    );

    store.connect().await.unwrap();
    assert_eq!(store.resolve(&["team/app/db:pw"]).await.unwrap(), ["scw-value"]);

    Ok(())
}

#[laravel::test]
async fn phase(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let authorized = |route: &str| {
        Mock::given(method("GET"))
            .and(path(route.to_string()))
            .and(header("authorization", "Bearer ServiceAccount ph-token"))
    };
    serve(&server, authorized("/v1/apps/app-1/"), json!({"sseEnabled": true}), 1).await;
    let secrets = authorized("/v1/secrets/")
        .and(query_param("app_id", "app-1"))
        .and(query_param("env", "production"))
        .and(query_param("path", "/"));
    serve(&server, secrets, json!([{"key": "TOKEN", "value": "ph-value"}]), 2).await;
    let store = Stored::new(
        "PHASE",
        "ServiceAccount ph-token",
        json!({"apiUrl": server.uri(), "appId": "app-1", "env": "production"}),
    );

    store.connect().await.unwrap();
    assert_eq!(store.resolve(&["TOKEN"]).await.unwrap(), ["ph-value"]);

    Ok(())
}

#[laravel::test]
async fn hashicorp_over_the_wire(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    let read = Mock::given(method("GET"))
        .and(path("/v1/secret/data/app"))
        .and(header("x-vault-token", "hvs.token"));
    serve(&server, read, json!({"data": {"data": {"a": "1", "b": "2"}}}), 1).await;
    // A row saved before the credential moved out of `config_json`.
    let user = create!(User {
        name: "Legacy",
        email: "legacy@example.com",
        password: "password123",
    })
    .await?;
    create!(VaultProvider {
        user_id: user.id,
        name: "old",
        provider_type: "HASHICORP",
        api_url: Some(server.uri()),
        auth_token: "",
        namespace: None::<String>,
        config_json: Some(r#"{"token":"hvs.token"}"#),
    })
    .await?;

    let env = "A=${{vault.old.app:a}}\nB=${{vault.old.app:b}}";
    let (text, _) = resolve_references(user.id, env, false).await.unwrap();
    assert_eq!(text, "A=1\nB=2");

    Ok(())
}

#[laravel::test]
async fn failures_name_the_reason(_app: Application) -> laravel::Result<()> {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401).set_body_json(json!({"messages": ["Invalid token"]})))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(403).set_body_json(json!({"__type": "AccessDeniedException"})))
        .mount(&server)
        .await;

    let doppler = Stored::new("DOPPLER", "bad", json!({"apiUrl": server.uri()}));
    let error = doppler.connect().await.unwrap_err();
    assert!(error.contains("HTTP 401") && error.contains("Invalid token"), "{error}");

    let ssm = Stored::new(
        "AWS_PARAMETER_STORE",
        "s",
        json!({"region": "eu-west-1", "accessKeyId": "AKID", "endpoint": server.uri()}),
    );
    let error = ssm.connect().await.unwrap_err();
    assert!(error.contains("ssm:DescribeParameters"), "{error}");

    let azure = Stored::new("AZURE", "s", json!({"vaultUri": server.uri()}));
    let error = azure.connect().await.unwrap_err();
    assert!(error.contains("Tenant ID is required"), "{error}");

    let empty = Stored::new("PHASE", "", json!({}));
    let error = empty.connect().await.unwrap_err();
    assert!(error.contains("missing"), "{error}");

    Ok(())
}
