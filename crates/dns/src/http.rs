use std::time::Duration;

use reqwest::{Client, Method, RequestBuilder};
use serde_json::Value;

use crate::{Error, Result};

#[derive(Clone)]
pub(crate) struct Api {
    client: Client,
    pub base: String,
    provider: &'static str,
}

impl Api {
    pub fn new(provider: &'static str, default_base: &str, endpoint: Option<&str>) -> Result<Self> {
        // Usually installed already; ring is the only provider this workspace builds...
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|error| Error::new(format!("{provider}: {error}")))?;

        Ok(Self {
            client,
            base: endpoint.unwrap_or(default_base).trim_end_matches('/').to_string(),
            provider,
        })
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, format!("{}{path}", self.base))
    }

    pub fn get(&self, path: &str) -> RequestBuilder {
        self.request(Method::GET, path)
    }

    pub fn post(&self, path: &str) -> RequestBuilder {
        self.request(Method::POST, path)
    }

    pub fn put(&self, path: &str) -> RequestBuilder {
        self.request(Method::PUT, path)
    }

    pub fn delete(&self, path: &str) -> RequestBuilder {
        self.request(Method::DELETE, path)
    }

    pub fn error(&self, message: impl AsRef<str>) -> Error {
        Error::new(format!("{}: {}", self.provider, message.as_ref()))
    }

    /// The JSON body of a successful response, or the provider's own reason for failing.
    pub async fn send(&self, request: RequestBuilder) -> Result<Value> {
        let response = request
            .send()
            .await
            .map_err(|error| self.error(format!("request failed: {}", error.without_url())))?;
        let status = response.status();
        let text = response
            .text()
            .await
            .map_err(|error| self.error(error.without_url().to_string()))?;
        let body: Option<Value> = serde_json::from_str(&text).ok();

        if !status.is_success() {
            let reason = body.as_ref().and_then(reason).unwrap_or_else(|| clip(&text));
            return Err(self.error(format!("HTTP {} {reason}", status.as_u16())));
        }

        match body {
            Some(body) => Ok(body),
            None if text.trim().is_empty() => Ok(Value::Null),
            None => Err(self.error(format!("unreadable response: {}", clip(&text)))),
        }
    }
}

pub(crate) fn reason(body: &Value) -> Option<String> {
    let direct = ["/message", "/detail", "/error/description", "/error/code", "/error"]
        .iter()
        .filter_map(|pointer| body.pointer(pointer).and_then(Value::as_str));
    let listed = body["errors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry["message"].as_str());
    let messages: Vec<&str> = direct.chain(listed).filter(|message| !message.is_empty()).collect();

    (!messages.is_empty()).then(|| messages.join(", "))
}

fn clip(text: &str) -> String {
    text.trim().chars().take(200).collect()
}

/// A string field, also accepting the numeric ids some providers send.
pub(crate) fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

pub(crate) fn rows(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}
