use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use aws_credential_types::Credentials;
use aws_sigv4::http_request::{SignableBody, SignableRequest, SigningSettings, sign};
use aws_sigv4::sign::v4;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, PendingRequest};
use serde_json::{Value, json};

use crate::models::{Environment, Project, Service, VaultProvider};

const PREFIX: &str = "${{vault.";

pub const PROVIDER_TYPES: [&str; 8] = [
    "HASHICORP",
    "DOPPLER",
    "INFISICAL",
    "AWS",
    "AWS_PARAMETER_STORE",
    "AZURE",
    "SCALEWAY",
    "PHASE",
];

pub const PROVIDER_NAME_MESSAGE: &str = "Use only letters, numbers, hyphens and underscores.";

/// A name that can sit inside a `${{vault.<name>.<secret>}}` reference.
pub fn is_provider_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Replaces every `${{vault.<provider>.<secret>}}` in the values of `env_text`, returning the
/// new text and the secrets it now holds. `dotenv` quotes them for a file Docker Compose parses.
pub async fn resolve_references(user_id: u64, env_text: &str, dotenv: bool) -> Result<(String, Vec<String>), String> {
    if !env_text.contains(PREFIX) {
        return Ok((env_text.to_string(), Vec::new()));
    }
    let providers = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user_id))
        .get()
        .await
        .map_err(|e| format!("Could not load vault providers: {e}"))?;

    let lines: Vec<&str> = env_text.lines().collect();
    let mut resolved = Vec::with_capacity(lines.len());
    let mut secrets = Vec::new();
    let mut stores = HashMap::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(key) = key_of(line).filter(|_| line.contains(PREFIX)) else {
            resolved.push(line.to_string());
            continue;
        };
        // An overridden line never reaches the container, so a stale reference in it must not fail.
        if overridden(&lines, index, key) {
            continue;
        }
        let mut value = line.split_once('=').map_or("", |(_, value)| value.trim()).to_string();
        if dotenv {
            value = unquote(&value).to_string();
        }
        let mut from = 0;
        while let Some((start, end)) = next_reference(&value, from).map_err(|error| format!("{key}: {error}"))? {
            let secret = read_reference(&providers, &mut stores, &value[start + PREFIX.len()..end])
                .await
                .map_err(|error| format!("{key}: {error}"))?;
            if secret.contains(['\n', '\r']) {
                return Err(format!(
                    "{key}: multi-line vault secrets cannot be passed as a variable."
                ));
            }
            value.replace_range(start..end + 2, &secret);
            from = start + secret.len();
            secrets.push(secret);
        }
        if dotenv && value.contains(['$', '#', '"', '\'', '\\', ' ']) {
            value = format!("'{}'", value.replace('\'', "\\'"));
        }
        resolved.push(format!("{key}={value}"));
    }

    Ok((resolved.join("\n"), secrets))
}

fn key_of(line: &str) -> Option<&str> {
    let line = line.trim();
    let (key, _) = line.split_once('=').filter(|_| !line.starts_with('#'))?;
    Some(key.trim())
}

fn overridden(lines: &[&str], index: usize, key: &str) -> bool {
    lines[index + 1..].iter().any(|later| key_of(later) == Some(key))
}

/// Where the next reference at or after `from` starts, and where its closing braces do.
fn next_reference(value: &str, from: usize) -> Result<Option<(usize, usize)>, &'static str> {
    let Some(start) = value[from..].find(PREFIX).map(|at| at + from) else {
        return Ok(None);
    };
    let inner = start + PREFIX.len();
    let end = value[inner..].find("}}").ok_or("unterminated vault reference.")?;
    Ok(Some((start, inner + end)))
}

/// The provider a reference names and the secret after it. The longest name wins, so
/// `prod.eu.x` reads from `prod.eu` even when `prod` exists too.
fn split_reference<'a, 'r>(providers: &'a [VaultProvider], reference: &'r str) -> Option<(&'a VaultProvider, &'r str)> {
    providers
        .iter()
        .filter_map(|provider| {
            let secret = reference.strip_prefix(&provider.name)?.strip_prefix('.')?;
            Some((provider, secret))
        })
        .max_by_key(|(provider, _)| provider.name.len())
}

/// Each reference that would be resolved from `env_text`, with the variable holding it.
fn references(env_text: &str) -> Result<Vec<(&str, &str)>, String> {
    let lines: Vec<&str> = env_text.lines().collect();
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(key) = key_of(line).filter(|key| !overridden(&lines, index, key)) else {
            continue;
        };
        let value = line.split_once('=').map_or("", |(_, value)| value);
        let mut from = 0;
        while let Some((start, end)) = next_reference(value, from).map_err(|error| format!("{key}: {error}"))? {
            found.push((key, &value[start + PREFIX.len()..end]));
            from = end + 2;
        }
    }
    Ok(found)
}

/// Rejects malformed references and unknown providers before `env_text` is saved.
pub async fn check_references(user_id: u64, env_text: &str) -> Result<(), String> {
    if !env_text.contains(PREFIX) {
        return Ok(());
    }
    let found = references(env_text)?;
    let providers = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user_id))
        .get()
        .await
        .map_err(|e| format!("Could not load vault providers: {e}"))?;
    for (key, reference) in found {
        if split_reference(&providers, reference).is_none_or(|(_, secret)| secret.is_empty()) {
            return Err(format!(
                "{key}: \"{reference}\" is not <provider>.<secret> for any of your vault providers."
            ));
        }
    }
    Ok(())
}

/// The environments and services whose variables read from each provider, by provider id.
pub async fn provider_usage(user_id: u64) -> laravel::Result<HashMap<u64, Vec<String>>> {
    let providers = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user_id))
        .get()
        .await?;
    let mut usage: HashMap<u64, Vec<String>> = HashMap::new();
    if providers.is_empty() {
        return Ok(usage);
    }

    let projects: HashMap<u64, String> = Project::query()
        .filter(Project::user_id.eq(user_id))
        .get()
        .await?
        .into_iter()
        .map(|project| (project.id, project.name))
        .collect();
    let ids: Vec<u64> = projects.keys().copied().collect();
    let environments = Environment::query()
        .filter(Environment::project_id.is_in(ids.clone()))
        .get()
        .await?;
    let services = Service::query().filter(Service::project_id.is_in(ids)).get().await?;

    let holders = environments
        .iter()
        .map(|environment| {
            let project = &projects[&environment.project_id];
            let label = format!("environment {project}/{}", environment.name);
            (label, &environment.env_vars_encrypted)
        })
        .chain(services.iter().map(|service| {
            let project = &projects[&service.project_id];
            let label = format!("service {project}/{}", service.name);
            (label, &service.env_vars_encrypted)
        }));
    for (label, env_vars) in holders {
        let Some(env_text) = env_vars else { continue };
        for line in env_text.lines().filter(|line| key_of(line).is_some()) {
            // Matched without parsing, so one malformed reference cannot hide the others.
            for reference in line.split(PREFIX).skip(1) {
                let reference = reference.split("}}").next().unwrap_or_default();
                if let Some((provider, _)) = split_reference(&providers, reference) {
                    let labels = usage.entry(provider.id).or_default();
                    if !labels.contains(&label) {
                        labels.push(label.clone());
                    }
                }
            }
        }
    }
    Ok(usage)
}

fn unquote(value: &str) -> &str {
    ['"', '\'']
        .iter()
        .find_map(|&quote| value.strip_prefix(quote)?.strip_suffix(quote))
        .unwrap_or(value)
}

async fn read_reference(
    providers: &[VaultProvider],
    stores: &mut HashMap<u64, Store>,
    reference: &str,
) -> Result<String, String> {
    let (provider, secret) =
        split_reference(providers, reference).ok_or_else(|| format!("no vault provider matches \"{reference}\"."))?;
    let store = stores.entry(provider.id).or_insert_with(|| {
        Store::new(
            &provider.name,
            &Connection {
                provider_type: &provider.provider_type,
                api_url: provider.api_url.as_deref(),
                auth_token: &provider.auth_token,
                namespace: provider.namespace.as_deref(),
                config_json: provider.config_json.as_deref(),
            },
        )
    });
    store.read(secret).await
}

/// What it takes to reach a secret store, saved or still in the form.
pub struct Connection<'a> {
    pub provider_type: &'a str,
    pub api_url: Option<&'a str>,
    pub auth_token: &'a str,
    pub namespace: Option<&'a str>,
    pub config_json: Option<&'a str>,
}

pub async fn test_connection(connection: &Connection<'_>) -> Result<String, String> {
    let mut store = Store::new("The vault endpoint", connection);
    store.test().await?;
    Ok(format!("Connected to {}.", store.kind))
}

/// The `config_json` key that holds a provider's credential.
fn secret_key(kind: &str) -> &'static str {
    match kind {
        "DOPPLER" => "serviceToken",
        "INFISICAL" | "AZURE" => "clientSecret",
        "AWS" | "AWS_PARAMETER_STORE" => "secretAccessKey",
        "SCALEWAY" => "secretKey",
        _ => "token",
    }
}

/// Splits the credential out of `config_json`: it belongs in the encrypted token column, and the
/// rest of the configuration is shown back to the browser.
pub fn take_secret(provider_type: &str, config_json: Option<&str>) -> (Option<String>, Option<String>) {
    let key = secret_key(&provider_type.trim().to_ascii_uppercase());
    let mut config = config_json.and_then(|json| serde_json::from_str::<Value>(json).ok());
    let Some(removed) = config
        .as_mut()
        .and_then(Value::as_object_mut)
        .and_then(|config| config.remove(key))
    else {
        return (config_json.map(str::to_string), None);
    };
    let secret = removed.as_str().filter(|secret| !secret.is_empty()).map(str::to_string);
    (config.map(|config| config.to_string()), secret)
}

struct Store {
    name: String,
    kind: String,
    token: String,
    api_url: String,
    namespace: String,
    config: Value,
    /// Responses of this run, so many references don't log in or download again.
    cache: HashMap<String, Value>,
}

impl Store {
    fn new(name: &str, connection: &Connection<'_>) -> Self {
        let kind = connection.provider_type.trim().to_ascii_uppercase();
        let config: Value = connection
            .config_json
            .and_then(|json| serde_json::from_str(json).ok())
            .unwrap_or_default();
        let token = match connection.auth_token.trim() {
            "" => config[secret_key(&kind)].as_str().unwrap_or_default().trim(),
            token => token,
        }
        .to_string();
        Self {
            name: name.to_string(),
            token,
            api_url: connection.api_url.unwrap_or_default().trim().to_string(),
            namespace: connection.namespace.unwrap_or_default().trim().to_string(),
            kind,
            config,
            cache: HashMap::new(),
        }
    }

    fn setting(&self, key: &str) -> Option<&str> {
        self.config[key]
            .as_str()
            .map(str::trim)
            .filter(|value| !value.is_empty())
    }

    fn required(&self, key: &str, label: &str) -> Result<&str, String> {
        self.setting(key)
            .ok_or_else(|| format!("{label} is required for {}.", self.kind))
    }

    fn base_url(&self, key: &str, default: &str) -> String {
        self.setting(key).unwrap_or(default).trim_end_matches('/').to_string()
    }

    fn check_token(&self) -> Result<(), String> {
        if self.token.is_empty() {
            return Err(format!(
                "The credential (token or secret) for {} is missing.",
                self.kind
            ));
        }
        Ok(())
    }

    async fn test(&mut self) -> Result<(), String> {
        self.check_token()?;
        match self.kind.as_str() {
            "HASHICORP" => {
                let url = format!("{}/v1/auth/token/lookup-self", self.hashicorp_url()?);
                self.send(self.hashicorp_get(&url), "the token lookup").await?;
            }
            "DOPPLER" => {
                self.doppler_secrets().await?;
            }
            "INFISICAL" => {
                let path = self.setting("secretPath").unwrap_or("/").to_string();
                self.infisical_secrets(&path).await?;
            }
            "AWS" => {
                self.aws(
                    "secretsmanager",
                    "secretsmanager.ListSecrets",
                    json!({"MaxResults": 1}),
                    "the secret list",
                )
                .await?;
            }
            "AWS_PARAMETER_STORE" => {
                let mut body = json!({"MaxResults": 1});
                if let Some(path) = self.parameter_path() {
                    body["ParameterFilters"] = json!([{"Key": "Path", "Option": "Recursive", "Values": [path]}]);
                }
                self.aws("ssm", "AmazonSSM.DescribeParameters", body, "the parameter list")
                    .await
                    .map_err(|error| {
                        if error.contains("AccessDenied") {
                            "The credentials work, but testing the connection needs ssm:DescribeParameters. \
                             References still resolve with ssm:GetParameter."
                                .to_string()
                        } else {
                            error
                        }
                    })?;
            }
            "AZURE" => {
                let url = format!("{}/secrets?api-version=7.4&maxresults=1", self.azure_url()?);
                let token = self.azure_token().await?;
                self.send(get(&url).token(token), "the secret list").await?;
            }
            "SCALEWAY" => {
                let request = get(&format!("{}/secrets", self.scaleway_url()?)).query(&[
                    ("project_id", self.required("projectId", "Project ID")?),
                    ("page_size", "1"),
                ]);
                self.send(request.header("X-Auth-Token", &self.token), "the secret list")
                    .await?;
            }
            "PHASE" => {
                let app_id = self.required("appId", "App ID")?;
                let url = format!(
                    "{}/v1/apps/{}/",
                    self.base_url("apiUrl", "https://api.phase.dev"),
                    urlencoding::encode(app_id)
                );
                let app = self.send(self.phase_get(&url), "the app").await?;
                if app["sseEnabled"] == json!(false) {
                    return Err("Enable Server-side Encryption (SSE) on this Phase app to use its API.".to_string());
                }
                self.phase_secrets().await?;
            }
            kind => return Err(format!("Unsupported vault provider type {kind}.")),
        }
        Ok(())
    }

    /// The value of `secret`, the part of a reference after the provider's name.
    async fn read(&mut self, secret: &str) -> Result<String, String> {
        self.check_token()?;
        match self.kind.as_str() {
            "HASHICORP" => self.read_hashicorp(secret).await,
            "DOPPLER" => {
                let secrets = self.doppler_secrets().await?;
                text(&secrets[secret]).ok_or_else(|| format!("{} has no secret \"{secret}\".", self.name))
            }
            "INFISICAL" => self.read_infisical(secret).await,
            "AWS" => self.read_aws_secret(secret).await,
            "AWS_PARAMETER_STORE" => {
                let name = self.parameter_name(secret);
                let what = format!("parameter \"{name}\"");
                let body = json!({"Name": name, "WithDecryption": true});
                let response = self.aws("ssm", "AmazonSSM.GetParameter", body, &what).await?;
                text(&response["Parameter"]["Value"]).ok_or_else(|| format!("{what} has no value."))
            }
            "AZURE" => self.read_azure(secret).await,
            "SCALEWAY" => self.read_scaleway(secret).await,
            "PHASE" => {
                let secrets = self.phase_secrets().await?;
                secrets
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|entry| entry["key"] == secret)
                    .and_then(|entry| text(&entry["value"]))
                    .ok_or_else(|| format!("{} has no secret \"{secret}\".", self.name))
            }
            kind => Err(format!("unsupported vault provider type {kind}.")),
        }
    }

    /// The configured Path Prefix, with one leading slash and no trailing one (`/` for the root).
    fn parameter_path(&self) -> Option<String> {
        let path = self.setting("parameterPath")?;
        Some(format!("/{}", path.trim_matches('/')))
    }

    /// Names starting with `/` (and ARNs) are complete; others live under the Path Prefix.
    fn parameter_name(&self, secret: &str) -> String {
        match self.parameter_path() {
            Some(path) if path != "/" && !secret.starts_with('/') && !secret.starts_with("arn:") => {
                format!("{path}/{secret}")
            }
            _ => secret.to_string(),
        }
    }

    async fn send(&self, request: PendingRequest, what: &str) -> Result<Value, String> {
        let response = request
            .await
            .map_err(|e| format!("could not reach {}: {e}", self.name))?;
        let status = response.status().as_u16();
        let body = response.json::<Value>();
        if !response.successful() {
            let body = body.unwrap_or_default();
            let detail = ["__type", "message", "Message", "messages", "error_description", "error"]
                .iter()
                .filter_map(|&key| match &body[key] {
                    Value::Array(messages) => messages.first().and_then(Value::as_str),
                    Value::Object(error) => error.get("message").and_then(Value::as_str),
                    value => value.as_str(),
                })
                .filter_map(|detail| detail.lines().next())
                .collect::<Vec<_>>()
                .join(": ");
            let detail = if detail.is_empty() {
                detail
            } else {
                format!(" ({detail})")
            };
            return Err(format!("{} returned HTTP {status} for {what}{detail}.", self.name));
        }
        body.map_err(|e| format!("{} sent an unreadable response: {e}", self.name))
    }

    async fn cached(&mut self, request: PendingRequest, what: &str) -> Result<Value, String> {
        if let Some(body) = self.cache.get(what) {
            return Ok(body.clone());
        }
        let body = self.send(request, what).await?;
        self.cache.insert(what.to_string(), body.clone());
        Ok(body)
    }

    fn hashicorp_url(&self) -> Result<&str, String> {
        Some(self.api_url.trim_end_matches('/'))
            .filter(|url| !url.is_empty())
            .ok_or_else(|| "API URL is required for HashiCorp Vault.".to_string())
    }

    fn hashicorp_get(&self, url: &str) -> PendingRequest {
        let request = get(url).header("X-Vault-Token", &self.token);
        if self.namespace.is_empty() {
            request
        } else {
            request.header("X-Vault-Namespace", &self.namespace)
        }
    }

    async fn read_hashicorp(&mut self, secret: &str) -> Result<String, String> {
        let (path, field) = secret
            .rsplit_once(':')
            .filter(|(path, field)| !path.is_empty() && !field.is_empty())
            .ok_or_else(|| format!("expected <path>:<field> after the provider name, got \"{secret}\"."))?;
        if path.contains(['?', '#', '%']) || path.split('/').any(|part| part == "..") {
            return Err(format!("invalid secret path \"{path}\"."));
        }
        let mount = self.setting("mount").unwrap_or("secret").trim_matches('/');
        let url = format!("{}/v1/{mount}/data/{}", self.hashicorp_url()?, path.trim_matches('/'));
        let body = self
            .cached(self.hashicorp_get(&url), &format!("secret \"{path}\""))
            .await?;
        text(&body["data"]["data"][field]).ok_or_else(|| format!("secret \"{path}\" has no field \"{field}\"."))
    }

    async fn doppler_secrets(&mut self) -> Result<Value, String> {
        let mut query = vec![("format", "json")];
        query.extend(self.setting("project").map(|project| ("project", project)));
        query.extend(self.setting("config").map(|config| ("config", config)));
        let url = format!(
            "{}/v3/configs/config/secrets/download",
            self.base_url("apiUrl", "https://api.doppler.com")
        );
        let request = get(&url).token(&self.token).query(&query);
        self.cached(request, "the secrets").await
    }

    async fn infisical_secrets(&mut self, path: &str) -> Result<Value, String> {
        let site = self.base_url("siteUrl", "https://app.infisical.com");
        let project = self.required("projectId", "Project ID")?.to_string();
        let environment = self.required("environmentSlug", "Environment")?.to_string();
        let login = client::post(format!("{site}/api/v1/auth/universal-auth/login"))
            .timeout(TIMEOUT)
            .json(json!({"clientId": self.required("clientId", "Client ID")?, "clientSecret": self.token}));
        let session = self.cached(login, "the login").await?;
        let token = text(&session["accessToken"]).ok_or_else(|| format!("{} sent no access token.", self.name))?;
        let request = get(&format!("{site}/api/v3/secrets/raw")).token(token).query(&[
            ("workspaceId", project.as_str()),
            ("environment", environment.as_str()),
            ("secretPath", path),
            ("expandSecretReferences", "true"),
            ("include_imports", "true"),
        ]);
        self.cached(request, &format!("the secrets at \"{path}\"")).await
    }

    /// `<KEY>` in the configured folder, or `<folder>:<KEY>` relative to it.
    async fn read_infisical(&mut self, secret: &str) -> Result<String, String> {
        let base = self.setting("secretPath").unwrap_or("/");
        let (path, key) = match secret.rsplit_once(':') {
            None => (base.to_string(), secret),
            Some((folder, key)) if !folder.is_empty() && !key.is_empty() => {
                let path = if folder.starts_with('/') {
                    folder.to_string()
                } else {
                    format!("{}/{folder}", base.trim_end_matches('/'))
                };
                (path, key)
            }
            Some(_) => return Err(format!("expected <path>:<KEY>, got \"{secret}\".")),
        };
        let body = self.infisical_secrets(&path).await?;
        let imported = body["imports"]
            .as_array()
            .into_iter()
            .flatten()
            .rev()
            .flat_map(|import| import["secrets"].as_array().into_iter().flatten());
        // The folder's own secrets win over imported ones.
        body["secrets"]
            .as_array()
            .into_iter()
            .flatten()
            .chain(imported)
            .find(|entry| entry["secretKey"] == key)
            .and_then(|entry| text(&entry["secretValue"]))
            .ok_or_else(|| format!("{} has no secret \"{key}\" at \"{path}\".", self.name))
    }

    /// Calls one of the AWS JSON APIs, signed with Signature Version 4.
    async fn aws(&mut self, service: &str, target: &str, body: Value, what: &str) -> Result<Value, String> {
        let region = self.required("region", "Region")?;
        let access_key = self.required("accessKeyId", "Access Key ID")?;
        let suffix = if region.starts_with("cn-") { ".cn" } else { "" };
        let url = format!(
            "{}/",
            self.base_url("endpoint", &format!("https://{service}.{region}.amazonaws.com{suffix}"))
        );
        let body = body.to_string();
        let headers = [("content-type", "application/x-amz-json-1.1"), ("x-amz-target", target)];
        let unsigned = |e: &dyn std::fmt::Display| format!("could not sign the request to {}: {e}", self.name);

        let identity = Credentials::new(access_key, &self.token, None, None, "vault-provider").into();
        let params = v4::SigningParams::builder()
            .identity(&identity)
            .region(region)
            .name(service)
            .time(SystemTime::now())
            .settings(SigningSettings::default())
            .build()
            .map_err(|e| unsigned(&e))?
            .into();
        let signable = SignableRequest::new("POST", &url, headers.into_iter(), SignableBody::Bytes(body.as_bytes()))
            .map_err(|e| unsigned(&e))?;
        let (signature, _) = sign(signable, &params).map_err(|e| unsigned(&e))?.into_parts();

        let mut request = client::post(&url)
            .timeout(TIMEOUT)
            .header("x-amz-target", target)
            .body(body.clone(), "application/x-amz-json-1.1");
        for (name, value) in signature.headers() {
            request = request.header(name, value);
        }
        self.cached(request, what).await
    }

    /// `<secret>` for the whole string, or `<secret>:<field>` for a key of a JSON secret.
    async fn read_aws_secret(&mut self, secret: &str) -> Result<String, String> {
        if secret.starts_with("arn:") {
            return Err("use the AWS secret's name, not its ARN.".to_string());
        }
        let (id, field) = match secret.rsplit_once(':') {
            Some((id, field)) => (id, Some(field)),
            None => (secret, None),
        };
        let what = format!("secret \"{id}\"");
        let response = self
            .aws(
                "secretsmanager",
                "secretsmanager.GetSecretValue",
                json!({"SecretId": id}),
                &what,
            )
            .await?;
        let value = text(&response["SecretString"])
            .ok_or_else(|| format!("{what} has no string value; binary secrets are not supported."))?;
        json_field(value, field, &what)
    }

    fn azure_url(&self) -> Result<String, String> {
        Ok(self
            .required("vaultUri", "Vault URI")?
            .trim_end_matches('/')
            .to_string())
    }

    async fn azure_token(&mut self) -> Result<String, String> {
        let url = format!(
            "{}/{}/oauth2/v2.0/token",
            self.base_url("authorityHost", "https://login.microsoftonline.com"),
            urlencoding::encode(self.required("tenantId", "Tenant ID")?)
        );
        let request = client::post(url).timeout(TIMEOUT).form([
            ("grant_type", "client_credentials"),
            ("client_id", self.required("clientId", "Client ID")?),
            ("client_secret", &self.token),
            ("scope", "https://vault.azure.net/.default"),
        ]);
        let session = self.cached(request, "the login").await?;
        text(&session["access_token"]).ok_or_else(|| format!("{} sent no access token.", self.name))
    }

    async fn read_azure(&mut self, secret: &str) -> Result<String, String> {
        if secret.is_empty() || !secret.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("invalid Azure secret name \"{secret}\"."));
        }
        let url = format!("{}/secrets/{secret}?api-version=7.4", self.azure_url()?);
        let token = self.azure_token().await?;
        let what = format!("secret \"{secret}\"");
        let body = self.cached(get(&url).token(token), &what).await?;
        text(&body["value"]).ok_or_else(|| format!("{what} has no value."))
    }

    fn scaleway_url(&self) -> Result<String, String> {
        let region = self.setting("region").unwrap_or("fr-par");
        if !region.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("invalid Scaleway region \"{region}\"."));
        }
        Ok(format!(
            "{}/secret-manager/v1beta1/regions/{region}",
            self.base_url("apiUrl", "https://api.scaleway.com")
        ))
    }

    /// `[<folder>/]<name>`, with `:<field>` for a key of a JSON secret.
    async fn read_scaleway(&mut self, secret: &str) -> Result<String, String> {
        let (full_name, field) = match secret.rsplit_once(':') {
            Some((name, field)) => (name, Some(field)),
            None => (secret, None),
        };
        let (folder, name) = full_name.rsplit_once('/').unwrap_or(("", full_name));
        if name.is_empty() {
            return Err(format!("expected [<folder>/]<name>[:<field>], got \"{secret}\"."));
        }
        let folder = format!("/{}", folder.trim_matches('/'));
        let request = get(&format!(
            "{}/secrets-by-path/versions/latest_enabled/access",
            self.scaleway_url()?
        ))
        .header("X-Auth-Token", &self.token)
        .query(&[
            ("project_id", self.required("projectId", "Project ID")?),
            ("secret_name", name),
            ("secret_path", &folder),
        ]);
        let what = format!("secret \"{full_name}\"");
        let body = self.cached(request, &what).await?;
        let value = body["data"]
            .as_str()
            .and_then(|data| STANDARD.decode(data).ok())
            .and_then(|data| String::from_utf8(data).ok())
            .ok_or_else(|| format!("{what} has no readable version."))?;
        json_field(value, field, &what)
    }

    fn phase_get(&self, url: &str) -> PendingRequest {
        // Phase's "copy" button includes the scheme, so a pasted token may already carry it.
        let token = self
            .token
            .trim_start_matches("Bearer ")
            .trim_start_matches("ServiceAccount ");
        get(url).header("Authorization", format!("Bearer ServiceAccount {token}"))
    }

    async fn phase_secrets(&mut self) -> Result<Value, String> {
        let url = format!("{}/v1/secrets/", self.base_url("apiUrl", "https://api.phase.dev"));
        let request = self.phase_get(&url).query(&[
            ("app_id", self.required("appId", "App ID")?),
            ("env", self.required("env", "Environment")?),
            ("path", self.setting("path").unwrap_or("/")),
        ]);
        self.cached(request, "the secrets").await
    }
}

const TIMEOUT: Duration = Duration::from_secs(10);

fn get(url: &str) -> PendingRequest {
    client::get(url).timeout(TIMEOUT).accept_json()
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(value) => Some(value.clone()),
        value => Some(value.to_string()),
    }
}

fn json_field(value: String, field: Option<&str>, what: &str) -> Result<String, String> {
    let Some(field) = field else {
        return Ok(value);
    };
    let parsed: Value =
        serde_json::from_str(&value).map_err(|_| format!("{what} is not JSON, so it has no field \"{field}\"."))?;
    text(&parsed[field]).ok_or_else(|| format!("{what} has no field \"{field}\"."))
}
