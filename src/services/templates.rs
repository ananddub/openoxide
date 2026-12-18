use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use laravel::cache;
use laravel::http::client;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::models::CertificateType;
use crate::services::routing::internal_prefix;

const DEFAULT_REGISTRY_BASE: &str = "https://openoxide-templates-worker.duanand6.workers.dev";
const DEFAULT_LEN: usize = 32;
const GENERATION_KEY: &str = "templates:generation";

fn registry_base() -> String {
    std::env::var("OPENOXIDE_TEMPLATE_REGISTRY_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_REGISTRY_BASE.to_string())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateMeta {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub logo: String,
    #[serde(default)]
    pub links: HashMap<String, String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TemplateFiles {
    pub compose: String,
    pub toml: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedDomain {
    pub service_name: String,
    pub port: i64,
    pub host: String,
    pub path: Option<String>,
    pub internal_path: Option<String>,
    pub https: bool,
    pub certificate_type: CertificateType,
    pub strip_path: bool,
}

#[derive(Debug, Clone)]
pub struct ResolvedMount {
    pub file_path: String,
    pub content: String,
}

#[derive(Debug, Default)]
pub struct ResolvedTemplate {
    pub env: String,
    pub domains: Vec<ResolvedDomain>,
    pub mounts: Vec<ResolvedMount>,
}

#[derive(Debug, Deserialize)]
struct TemplateToml {
    #[serde(default)]
    variables: HashMap<String, toml::Value>,
    #[serde(default)]
    config: ConfigSection,
}

#[derive(Debug, Default, Deserialize)]
struct ConfigSection {
    #[serde(default)]
    env: EnvSection,
    #[serde(default)]
    domains: Vec<DomainEntry>,
    #[serde(default)]
    mounts: Vec<MountEntry>,
}

#[derive(Debug, Deserialize)]
struct MountEntry {
    #[serde(rename = "filePath", default)]
    file_path: String,
    #[serde(default)]
    content: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum EnvSection {
    Table(HashMap<String, toml::Value>),
    List(Vec<toml::Value>),
}

impl Default for EnvSection {
    fn default() -> Self {
        Self::List(Vec::new())
    }
}

#[derive(Debug, Deserialize)]
struct DomainEntry {
    #[serde(rename = "serviceName", default)]
    service_name: String,
    #[serde(default)]
    port: i64,
    #[serde(default)]
    host: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(rename = "internalPath", alias = "internal_path", default)]
    internal_path: Option<String>,
    #[serde(default)]
    https: Option<bool>,
    #[serde(rename = "certificateType", alias = "certificate_type", default)]
    certificate_type: Option<CertificateType>,
    #[serde(rename = "stripPath", alias = "strip_path", default)]
    strip_path: bool,
}

/// What a template can reference besides its own `[variables]`.
#[derive(Debug, Default)]
pub struct ResolveOptions<'a> {
    pub server_ip: Option<&'a str>,
    pub project_name: Option<&'a str>,
    pub environment: Option<&'a str>,
    /// Values the user typed for `[variables]`; they win over the template's own.
    pub overrides: HashMap<String, String>,
}

pub async fn list_templates() -> Result<Vec<TemplateMeta>, String> {
    let url = format!("{}/meta.json", registry_base());
    remember(&url, async || {
        let resp = client::get(&url)
            .await
            .map_err(|e| laravel::Error::msg(format!("Template registry unreachable: {e}")))?;
        if !resp.successful() {
            return Err(laravel::Error::msg(format!(
                "Template registry returned {}",
                resp.status()
            )));
        }
        resp.json::<Vec<TemplateMeta>>()
            .map_err(|e| laravel::Error::msg(format!("Invalid template catalog: {e}")))
    })
    .await
}

pub async fn fetch_template_file(template_id: &str, filename: &str) -> Result<String, String> {
    let url = template_file_url(template_id, filename);
    remember(&url, async || {
        let resp = client::get(&url)
            .await
            .map_err(|e| laravel::Error::msg(format!("Template file fetch failed: {e}")))?;
        if !resp.successful() {
            return Err(laravel::Error::msg(format!(
                "Template file '{filename}' for '{template_id}' returned {}",
                resp.status()
            )));
        }
        Ok(resp.text().to_string())
    })
    .await
}

/// Makes the next catalog and file lookups go back to the registry.
pub async fn refresh() -> laravel::Result<()> {
    cache::increment_or_add(GENERATION_KEY, 1, 1.day()).await?;

    Ok(())
}

/// Caches a successful registry response for an hour; failures are never cached.
async fn remember<T, Fut>(url: &str, fetch: impl FnOnce() -> Fut) -> Result<T, String>
where
    T: Serialize + serde::de::DeserializeOwned,
    Fut: Future<Output = laravel::Result<T>>,
{
    async {
        // Bumping the generation orphans every entry, since file keys cannot be listed to forget them...
        let generation: i64 = cache::get(GENERATION_KEY).await?.unwrap_or_default();
        cache::remember(&format!("templates:{generation}:{url}"), 1.hour(), fetch).await
    }
    .await
    .map_err(|error: laravel::Error| error.to_string())
}

pub async fn fetch_template_logo(template_id: &str, filename: &str) -> laravel::Result<client::Response> {
    let response = client::get(template_file_url(template_id, filename))
        .await
        .map_err(|e| laravel::Error::msg(format!("Template logo fetch failed: {e}")))?;
    if !response.successful()
        || !response
            .header("content-type")
            .is_some_and(|content_type| content_type.starts_with("image/"))
    {
        return Err(laravel::abort(404));
    }
    Ok(response)
}

fn template_file_url(template_id: &str, filename: &str) -> String {
    format!(
        "{}/blueprints/{}/{}",
        registry_base(),
        urlencoding::encode(template_id),
        urlencoding::encode(filename),
    )
}

pub async fn fetch_template_files(template_id: &str) -> Result<TemplateFiles, String> {
    let compose = fetch_template_file(template_id, "docker-compose.yml").await?;
    let toml = fetch_template_file(template_id, "template.toml")
        .await
        .unwrap_or_default();
    Ok(TemplateFiles { compose, toml })
}

pub fn expand_env_template(env_block: &str) -> String {
    let mut ctx = Ctx::new(&ResolveOptions::default());
    let vars = HashMap::new();
    env_block
        .lines()
        .map(|line| ctx.substitute(line, &vars))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn resolve_template_toml(template_toml: &str, server_ip: Option<&str>) -> Option<ResolvedTemplate> {
    let options = ResolveOptions {
        server_ip,
        ..Default::default()
    };
    resolve_template_toml_with(template_toml, &options)
}

pub fn resolve_template_toml_with(template_toml: &str, options: &ResolveOptions<'_>) -> Option<ResolvedTemplate> {
    let parsed: TemplateToml = toml::from_str(template_toml).ok()?;
    let mut ctx = Ctx::new(options);

    let mut vars: HashMap<String, String> = HashMap::new();
    for (name, value) in &parsed.variables {
        if let Some(text) = value.as_str() {
            vars.insert(name.clone(), ctx.substitute(text, &HashMap::new()));
        }
    }
    for (name, value) in &options.overrides {
        if vars.contains_key(name) && !value.trim().is_empty() {
            vars.insert(name.clone(), value.clone());
        }
    }
    let names: Vec<String> = vars.keys().cloned().collect();
    for name in names {
        let current = vars.get(&name).cloned().unwrap_or_default();
        let resolved = ctx.substitute(&current, &vars);
        vars.insert(name, resolved);
    }

    let env_lines: Vec<String> = match &parsed.config.env {
        EnvSection::Table(table) => table
            .iter()
            .map(|(key, value)| {
                let raw = value_to_string(value);
                format!("{key}={}", ctx.substitute(&raw, &vars))
            })
            .collect(),
        EnvSection::List(list) => list
            .iter()
            .filter_map(|item| match item {
                toml::Value::String(entry) => Some(ctx.substitute(entry, &vars)),
                toml::Value::Table(table) => table
                    .iter()
                    .next()
                    .map(|(key, value)| format!("{key}={}", ctx.substitute(&value_to_string(value), &vars))),
                _ => None,
            })
            .collect(),
    };

    let domains: Vec<ResolvedDomain> = parsed
        .config
        .domains
        .into_iter()
        .filter(|domain| !domain.service_name.is_empty())
        .map(|domain| {
            let host = match domain.host {
                Some(host) => ctx.substitute(&host, &vars),
                None => ctx.random_domain(),
            };
            let https = domain.https.unwrap_or(false);
            let certificate_type = match (domain.certificate_type, https) {
                (Some(kind), _) => kind,
                (None, true) => CertificateType::LetsEncrypt,
                (None, false) => CertificateType::None,
            };
            ResolvedDomain {
                service_name: domain.service_name,
                port: domain.port,
                host,
                path: domain.path,
                internal_path: domain.internal_path.as_deref().and_then(internal_prefix),
                https,
                certificate_type,
                strip_path: domain.strip_path,
            }
        })
        .collect();

    let mounts: Vec<ResolvedMount> = parsed
        .config
        .mounts
        .into_iter()
        .filter(|mount| !mount.file_path.is_empty())
        .map(|mount| ResolvedMount {
            file_path: ctx.substitute(&mount.file_path, &vars),
            content: ctx.substitute(&mount.content, &vars),
        })
        .collect();

    if env_lines.is_empty() && domains.is_empty() && mounts.is_empty() {
        return None;
    }

    Some(ResolvedTemplate {
        env: env_lines.join("\n"),
        domains,
        mounts,
    })
}

fn value_to_string(value: &toml::Value) -> String {
    match value {
        toml::Value::String(s) => s.clone(),
        toml::Value::Integer(i) => i.to_string(),
        toml::Value::Boolean(b) => b.to_string(),
        toml::Value::Float(f) => f.to_string(),
        other => other.to_string(),
    }
}

struct Ctx {
    server_ip: Option<String>,
    project_name: String,
    environment: String,
}

impl Ctx {
    fn new(options: &ResolveOptions<'_>) -> Self {
        Self {
            server_ip: options.server_ip.map(str::to_owned),
            project_name: options.project_name.unwrap_or_default().to_owned(),
            // Deployments without a selected environment use `production` too.
            environment: options
                .environment
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or("production")
                .to_owned(),
        }
    }

    fn substitute(&mut self, input: &str, vars: &HashMap<String, String>) -> String {
        let bytes = input.as_bytes();
        let mut out = String::with_capacity(input.len());
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'$'
                && i + 1 < bytes.len()
                && bytes[i + 1] == b'{'
                && let Some(end) = find_close_brace(bytes, i + 2)
            {
                let inner = input[i + 2..end].trim();
                if let Some(value) = vars.get(inner) {
                    out.push_str(value);
                } else if let Some(value) = self.generate(inner, vars) {
                    out.push_str(&value);
                } else {
                    out.push_str(&input[i..=end]);
                }
                i = end + 1;
                continue;
            }
            let ch_len = utf8_len(bytes[i]);
            out.push_str(&input[i..i + ch_len]);
            i += ch_len;
        }
        out
    }

    fn generate(&mut self, body: &str, vars: &HashMap<String, String>) -> Option<String> {
        let (keyword, arg) = match body.split_once(':') {
            Some((keyword, arg)) => (keyword.trim(), Some(arg.trim())),
            None => (body.trim(), None),
        };
        let len = arg.and_then(|value| value.parse::<usize>().ok());

        Some(match keyword.to_ascii_lowercase().as_str() {
            "password" => random_password(len.unwrap_or(16)),
            "base64" => random_base64(len.unwrap_or(DEFAULT_LEN)),
            "hex" | "hash" => random_hex(len.unwrap_or(8)),
            "uuid" => uuid::Uuid::new_v4().to_string(),
            "domain" => self.random_domain(),
            "project_name" => self.project_name.clone(),
            "environment" => self.environment.clone(),
            "email" => format!("{}@example.com", random_username()),
            "username" => random_username(),
            "jwt" => sign_jwt(arg, vars),
            "randomport" => (10000 + (random_bytes(2)[0] as u32 % 55000)).to_string(),
            "timestamp" | "timestampms" => match arg {
                Some(date) => parse_rfc3339_millis(date).to_string(),
                None => now_millis().to_string(),
            },
            "timestamps" => match arg {
                Some(date) => (parse_rfc3339_millis(date) / 1000).to_string(),
                None => (now_millis() / 1000).to_string(),
            },
            _ => return None,
        })
    }

    fn random_domain(&self) -> String {
        let hash = random_hex(3);
        match self.server_ip.as_deref().filter(|ip| !ip.trim().is_empty()) {
            Some(ip) => format!("{hash}-{}.sslip.io", ip.replace('.', "-")),
            None => format!("{hash}.sslip.io"),
        }
    }
}

fn utf8_len(first: u8) -> usize {
    match first {
        b if b < 0x80 => 1,
        b if b >> 5 == 0b110 => 2,
        b if b >> 4 == 0b1110 => 3,
        _ => 4,
    }
}

fn find_close_brace(bytes: &[u8], start: usize) -> Option<usize> {
    (start..bytes.len()).find(|&idx| bytes[idx] == b'}')
}

fn random_bytes(count: usize) -> Vec<u8> {
    let mut bytes = vec![0_u8; count.max(1)];
    let _ = getrandom::fill(&mut bytes);
    bytes
}

fn random_password(len: usize) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let len = len.clamp(1, 128);
    random_bytes(len)
        .into_iter()
        .map(|byte| ALPHABET[(byte as usize) % ALPHABET.len()] as char)
        .collect()
}

fn random_base64(bytes: usize) -> String {
    base64::engine::general_purpose::STANDARD.encode(random_bytes(bytes.clamp(1, 256)))
}

fn random_hex(bytes: usize) -> String {
    random_bytes(bytes.clamp(1, 256))
        .into_iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn random_username() -> String {
    format!("user{}", random_hex(4))
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn parse_rfc3339_millis(date: &str) -> i64 {
    date.trim()
        .parse::<laravel::time::Timestamp>()
        .map(|ts| ts.as_millisecond())
        .unwrap_or(0)
}

fn sign_jwt(arg: Option<&str>, vars: &HashMap<String, String>) -> String {
    let Some(arg) = arg else {
        return random_base64(DEFAULT_LEN);
    };
    if arg.chars().all(|c| c.is_ascii_digit()) && !arg.is_empty() {
        let n = arg.parse::<usize>().unwrap_or(DEFAULT_LEN);
        return random_base64(n);
    }
    let (secret_ref, payload_ref) = match arg.split_once(':') {
        Some((secret, payload)) => (secret.trim(), payload.trim()),
        None => (arg.trim(), ""),
    };
    let secret = vars.get(secret_ref).cloned().unwrap_or_else(|| secret_ref.to_owned());
    let payload = vars.get(payload_ref).cloned().unwrap_or_else(|| payload_ref.to_owned());
    let payload = if payload.trim_start().starts_with('{') {
        payload
    } else {
        "{}".to_owned()
    };
    hs256(&secret, &payload)
}

fn hs256(secret: &str, payload_json: &str) -> String {
    let header = base64url(br#"{"alg":"HS256","typ":"JWT"}"#);
    let payload = base64url(payload_json.as_bytes());
    let signing_input = format!("{header}.{payload}");

    let signature = hmac_sha256(secret.as_bytes(), signing_input.as_bytes());
    format!("{signing_input}.{}", base64url(&signature))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut k = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = Sha256::digest(key);
        k[..32].copy_from_slice(&hashed);
    } else {
        k[..key.len()].copy_from_slice(key);
    }

    let mut ipad = [0x36u8; BLOCK_SIZE];
    let mut opad = [0x5cu8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_hash);
    outer.finalize().into()
}

fn base64url(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

/// What a new service takes from its template's `template.toml`.
pub struct TemplateDefaults {
    pub env_vars: Option<String>,
    pub domain: Option<String>,
    pub port: i32,
    pub domains: Vec<ResolvedDomain>,
    pub mounts: Vec<ResolvedMount>,
}

pub fn defaults(template_toml: &str, options: &ResolveOptions<'_>) -> TemplateDefaults {
    let mut defaults = TemplateDefaults {
        env_vars: None,
        domain: None,
        port: 3000,
        domains: Vec::new(),
        mounts: Vec::new(),
    };
    if template_toml.trim().is_empty() {
        return defaults;
    }

    let Some(resolved) = resolve_template_toml_with(template_toml, options) else {
        let expanded = expand_env_template(template_toml);
        defaults.env_vars = (!expanded.trim().is_empty()).then_some(expanded);
        return defaults;
    };

    defaults.env_vars = (!resolved.env.is_empty()).then_some(resolved.env);
    defaults.domains = resolved
        .domains
        .iter()
        .filter(|d| !d.host.is_empty())
        .cloned()
        .collect();
    defaults.mounts = resolved.mounts;
    if let Some(first) = resolved.domains.first() {
        defaults.domain = (!first.host.is_empty()).then(|| first.host.clone());
        if first.port > 0 && first.port <= i32::MAX as i64 {
            defaults.port = first.port as i32;
        }
    }
    defaults
}
