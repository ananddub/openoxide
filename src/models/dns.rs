use laravel::auth::policy;
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::models::{User, can_use};

#[model]
pub struct DnsProvider {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub name: String,
    pub provider_type: String,
    /// The provider's credentials as a JSON object.
    #[serde(skip_serializing)]
    pub config: Encrypted<String>,
    pub last_test_status: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[has_many]
    pub zones: HasMany<DnsZone>,
}

#[model]
pub struct DnsZone {
    pub id: u64,
    pub dns_provider_id: u64,
    /// The provider's own id for the zone.
    pub zone_id: String,
    pub name: String,
    pub last_synced_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub records: HasMany<DnsRecord>,
}

/// A local cache of what the provider holds.
#[model]
pub struct DnsRecord {
    pub id: u64,
    pub dns_zone_id: u64,
    pub provider_record_id: String,
    pub name: String,
    pub record_type: String,
    pub content: String,
    pub ttl: i64,
    #[default]
    pub proxied: bool,
    /// Why the record is read-only here, such as a Route 53 alias.
    pub note: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Zones and records belong to whoever owns their provider.
pub struct DnsProviderPolicy;

#[policy]
impl DnsProviderPolicy {
    pub fn view(user: &User, provider: &DnsProvider) -> bool {
        can_use(user, provider.user_id, provider.workspace_id)
    }

    pub fn update(user: &User, provider: &DnsProvider) -> bool {
        can_use(user, provider.user_id, provider.workspace_id)
    }

    pub fn delete(user: &User, provider: &DnsProvider) -> bool {
        can_use(user, provider.user_id, provider.workspace_id)
    }
}
