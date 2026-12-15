use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::http::dto::dns::DeleteDnsRecords;
use crate::http::handlers::dns_records::{client, refreshed};
use crate::models::{DnsRecord, DnsZone, User};
use crate::services::dns::Dns;

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    mut dns_zone: DnsZone,
    gateway: Inject<Dns>,
    Valid(form): Valid<DeleteDnsRecords>,
) -> laravel::Result<Redirect> {
    let (_, client) = client(&user, &dns_zone, &gateway).await?;
    let records = DnsRecord::query()
        .filter(DnsRecord::dns_zone_id.eq(dns_zone.id))
        .filter(DnsRecord::id.is_in(&form.ids))
        .filter(DnsRecord::note.is_null())
        .get()
        .await?;

    let mut deleted = 0;
    let mut failure = None;
    for record in records {
        match client
            .delete_record(&dns_zone.zone_id, &record.provider_record_id)
            .await
        {
            Ok(()) => {
                record.delete().await?;
                deleted += 1;
            }
            Err(error) => failure = Some(error.to_string()),
        }
    }

    let status = match failure {
        Some(error) => format!("Deleted {deleted} records; some failed. {error}"),
        None => format!("Deleted {deleted} records."),
    };
    refreshed(&mut dns_zone, client.as_ref(), &status).await
}
