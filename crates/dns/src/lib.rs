//! Managed DNS providers behind one [`Provider`] trait.
//!
//! Record names are always fully qualified and without a trailing dot. MX and SRV values
//! carry their priority inline (`10 mail.example.com`).

mod http;
mod name;
mod providers;

use std::collections::BTreeMap;
use std::fmt;

use async_trait::async_trait;

pub const RECORD_TYPES: [&str; 9] = ["A", "AAAA", "CNAME", "MX", "TXT", "NS", "SRV", "CAA", "PTR"];

pub const OVH_REGIONS: [&str; 7] = [
    "ovh-eu",
    "ovh-ca",
    "ovh-us",
    "kimsufi-eu",
    "kimsufi-ca",
    "soyoustart-eu",
    "soyoustart-ca",
];

pub type Credentials = BTreeMap<String, String>;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub struct Error(String);

impl Error {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Cloudflare,
    Route53,
    Hostinger,
    Porkbun,
    Infomaniak,
    Ovh,
    Spaceship,
}

impl Kind {
    pub const ALL: [Kind; 7] = [
        Kind::Cloudflare,
        Kind::Route53,
        Kind::Hostinger,
        Kind::Porkbun,
        Kind::Infomaniak,
        Kind::Ovh,
        Kind::Spaceship,
    ];

    /// The stored identifier.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Cloudflare => "CLOUDFLARE",
            Kind::Route53 => "ROUTE53",
            Kind::Hostinger => "HOSTINGER",
            Kind::Porkbun => "PORKBUN",
            Kind::Infomaniak => "INFOMANIAK",
            Kind::Ovh => "OVH",
            Kind::Spaceship => "SPACESHIP",
        }
    }

    pub fn parse(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Credential keys that identify an account without granting access to it.
    pub fn public_fields(self) -> &'static [&'static str] {
        match self {
            Kind::Cloudflare | Kind::Hostinger | Kind::Infomaniak => &[],
            Kind::Route53 => &["accessKeyId"],
            Kind::Porkbun | Kind::Spaceship => &["apiKey"],
            Kind::Ovh => &["endpoint", "applicationKey"],
        }
    }

    /// The record types this provider can write.
    pub fn record_types(self) -> &'static [&'static str] {
        match self {
            Kind::Spaceship => &["A", "AAAA", "CNAME", "MX", "TXT", "NS"],
            _ => &RECORD_TYPES,
        }
    }

    /// Lowest and highest TTL in seconds this provider accepts for a record that is not automatic.
    pub fn ttl_range(self) -> (u32, Option<u32>) {
        match self {
            Kind::Route53 => (1, None),
            Kind::Porkbun => (600, None),
            Kind::Infomaniak => (60, Some(86_400)),
            Kind::Cloudflare | Kind::Hostinger | Kind::Ovh | Kind::Spaceship => (60, None),
        }
    }

    /// Credential keys that must be filled in.
    pub fn required_fields(self) -> &'static [&'static str] {
        match self {
            Kind::Cloudflare | Kind::Hostinger | Kind::Infomaniak => &["apiToken"],
            Kind::Route53 => &["accessKeyId", "secretAccessKey"],
            Kind::Porkbun => &["apiKey", "secretApiKey"],
            Kind::Ovh => &["applicationKey", "applicationSecret", "consumerKey"],
            Kind::Spaceship => &["apiKey", "apiSecret"],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zone {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// The provider's id, or a synthetic one for providers that have none.
    pub id: String,
    pub record_type: String,
    pub name: String,
    pub content: String,
    pub ttl: u32,
    pub proxied: Option<bool>,
    /// Set when the record can only be changed in the provider's console, and says what it is.
    pub note: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RecordInput {
    pub record_type: String,
    pub name: String,
    pub content: String,
    pub ttl: Option<u32>,
    pub proxied: bool,
}

#[async_trait]
pub trait Provider: Send + Sync {
    /// Proves the credentials work without writing anything.
    async fn test_connection(&self) -> Result<()>;
    async fn list_zones(&self) -> Result<Vec<Zone>>;
    async fn list_records(&self, zone_id: &str) -> Result<Vec<Record>>;
    async fn create_record(&self, zone_id: &str, record: &RecordInput) -> Result<()>;
    async fn update_record(&self, zone_id: &str, record_id: &str, record: &RecordInput) -> Result<()>;
    async fn delete_record(&self, zone_id: &str, record_id: &str) -> Result<()>;
}

/// Builds a client for one account. `endpoint` replaces the provider's API base URL.
pub fn connect(kind: Kind, credentials: Credentials, endpoint: Option<&str>) -> Result<Box<dyn Provider>> {
    if let Some(missing) = kind
        .required_fields()
        .iter()
        .find(|field| credentials.get(**field).is_none_or(|value| value.trim().is_empty()))
    {
        return Err(Error::new(format!("{} is required.", missing)));
    }

    if kind == Kind::Ovh
        && let Some(region) = credentials.get("endpoint").map(|region| region.trim())
        && !region.is_empty()
        && !OVH_REGIONS.contains(&region)
    {
        return Err(Error::new(format!("Unsupported OVH endpoint: {region}.")));
    }

    providers::build(kind, credentials, endpoint)
}
