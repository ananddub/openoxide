use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions;
use crate::models::{DnsProvider, DnsProviderPolicy, DnsRecord, DnsZone, User};
use crate::services::dns::Dns;

pub async fn show(
    Authenticated(user): Authenticated<User>,
    mut dns_zone: DnsZone,
    gateway: Inject<Dns>,
) -> laravel::Result<Page> {
    let provider = DnsProvider::find_or_fail(dns_zone.dns_provider_id).await?;
    user.authorize(DnsProviderPolicy::view, &provider).await?;

    // A zone never read, or read as empty, is asked for again...
    let cached = DnsRecord::query()
        .filter(DnsRecord::dns_zone_id.eq(dns_zone.id))
        .first()
        .await?;
    let mut sync_error = None;
    if dns_zone.last_synced_at.is_none() || cached.is_none() {
        sync_error = match gateway.client(&provider) {
            Ok(client) => actions::dns::sync_records(&mut dns_zone, client.as_ref()).await?.err(),
            Err(error) => Some(error.to_string()),
        };
    }

    let records = DnsRecord::query()
        .filter(DnsRecord::dns_zone_id.eq(dns_zone.id))
        .order_by(DnsRecord::name.asc())
        .order_by(DnsRecord::record_type.asc())
        .order_by(DnsRecord::id.asc())
        .get()
        .await?;

    Ok(inertia::render(
        "DnsRecords",
        props! {
            provider => provider,
            zone => dns_zone,
            records => records,
            sync_error => sync_error,
        },
    ))
}
