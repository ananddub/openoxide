use laravel::validation::Sometimes;

use crate::models::DnsProvider;

#[laravel::input]
pub struct SaveDnsProvider {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(20))]
    pub provider_type: String,
    #[validate(required, max_length(4000))]
    pub config_json: String,
}

/// The type is fixed, since the cached zones belong to it.
#[laravel::input]
pub struct UpdateDnsProvider {
    #[validate(required, max_length(120))]
    pub name: Sometimes<String>,
    /// Empty fields keep the stored credential, which the form never shows.
    #[validate(max_length(4000))]
    pub config_json: Option<String>,
}

unique_name_per_user!(
    SaveDnsProvider,
    DnsProvider,
    "dns_provider",
    "A DNS provider with this name already exists."
);

unique_name_per_user!(
    UpdateDnsProvider,
    DnsProvider,
    "dns_provider",
    "A DNS provider with this name already exists."
);

#[laravel::input]
#[validate(authenticated)]
pub struct TestDnsInput {
    #[validate(required, max_length(20))]
    pub provider_type: String,
    #[validate(required, max_length(4000))]
    pub config_json: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveDnsRecord {
    #[validate(required, max_length(10))]
    pub record_type: String,
    /// A label, `@` for the zone itself, or the full name.
    #[validate(required, max_length(253))]
    pub name: String,
    #[validate(required, max_length(4000))]
    pub content: String,
    pub ttl: Option<u32>,
    pub proxied: Option<bool>,
}

/// Typed credentials are tried over the stored ones, without saving them.
#[laravel::input]
#[validate(authenticated)]
pub struct TestSavedDnsInput {
    #[validate(max_length(4000))]
    pub config_json: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct DeleteDnsRecords {
    #[validate(required)]
    pub ids: Vec<u64>,
}
