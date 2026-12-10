use crate::models::DnsProvider;

/// Opens API clients for stored DNS providers.
#[derive(Default)]
pub struct Dns {
    endpoint: Option<String>,
}

impl Dns {
    /// Sends every provider's calls to one base URL, for tests.
    pub fn at(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: Some(endpoint.into()),
        }
    }

    pub fn client(&self, provider: &DnsProvider) -> dns::Result<Box<dyn dns::Provider>> {
        let credentials = serde_json::from_str(&provider.config).unwrap_or_default();
        self.connect(&provider.provider_type, credentials)
    }

    pub fn connect(&self, provider_type: &str, credentials: dns::Credentials) -> dns::Result<Box<dyn dns::Provider>> {
        // Validation only lets known types through...
        let kind = dns::Kind::parse(provider_type).unwrap_or(dns::Kind::Cloudflare);
        dns::connect(kind, credentials, self.endpoint.as_deref())
    }
}
