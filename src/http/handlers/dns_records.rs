use laravel::auth::Authenticated;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions;
use crate::http::dto::dns::SaveDnsRecord;
use crate::models::{DnsProvider, DnsProviderPolicy, DnsRecord, DnsZone, User};
use crate::services::dns::Dns;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut dns_zone: DnsZone,
    gateway: Inject<Dns>,
    Valid(form): Valid<SaveDnsRecord>,
) -> laravel::Result<Redirect> {
    let (provider, client) = client(&user, &dns_zone, &gateway).await?;
    let record = input(&provider, &dns_zone, &form)?;

    if let Err(error) = client.create_record(&dns_zone.zone_id, &record).await {
        invalid!(content => error.to_string());
    }

    refreshed(&mut dns_zone, client.as_ref(), "DNS record created.").await
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    dns_record: DnsRecord,
    gateway: Inject<Dns>,
    Valid(form): Valid<SaveDnsRecord>,
) -> laravel::Result<Redirect> {
    let mut zone = DnsZone::find_or_fail(dns_record.dns_zone_id).await?;
    let (provider, client) = client(&user, &zone, &gateway).await?;
    ensure_editable(&dns_record)?;
    let record = input(&provider, &zone, &form)?;

    let updated = client
        .update_record(&zone.zone_id, &dns_record.provider_record_id, &record)
        .await;
    if let Err(error) = updated {
        invalid!(content => error.to_string());
    }

    refreshed(&mut zone, client.as_ref(), "DNS record updated.").await
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    dns_record: DnsRecord,
    gateway: Inject<Dns>,
) -> laravel::Result<Redirect> {
    let mut zone = DnsZone::find_or_fail(dns_record.dns_zone_id).await?;
    let (_, client) = client(&user, &zone, &gateway).await?;
    ensure_editable(&dns_record)?;

    if let Err(error) = client
        .delete_record(&zone.zone_id, &dns_record.provider_record_id)
        .await
    {
        return Ok(Redirect::back().with("status", format!("Delete failed. {error}")));
    }
    dns_record.delete().await?;

    refreshed(&mut zone, client.as_ref(), "DNS record deleted.").await
}

fn ensure_editable(record: &DnsRecord) -> laravel::Result<()> {
    if record.note.is_some() {
        invalid!(content => "This record can only be changed in the provider's console.");
    }

    Ok(())
}

pub(crate) async fn client(
    user: &User,
    zone: &DnsZone,
    gateway: &Dns,
) -> laravel::Result<(DnsProvider, Box<dyn dns::Provider>)> {
    let provider = DnsProvider::find_or_fail(zone.dns_provider_id).await?;
    user.authorize(DnsProviderPolicy::update, &provider).await?;

    match gateway.client(&provider) {
        Ok(client) => Ok((provider, client)),
        Err(error) => invalid!(content => error.to_string()),
    }
}

fn input(provider: &DnsProvider, zone: &DnsZone, form: &SaveDnsRecord) -> laravel::Result<dns::RecordInput> {
    let kind = dns::Kind::parse(&provider.provider_type);
    let supported = kind.map_or(&[][..], dns::Kind::record_types);
    if !supported.contains(&form.record_type.as_str()) {
        invalid!(record_type => "This provider does not support that record type.");
    }
    let cloudflare = kind == Some(dns::Kind::Cloudflare);
    let proxied =
        cloudflare && matches!(form.record_type.as_str(), "A" | "AAAA" | "CNAME") && form.proxied.unwrap_or(false);
    // Cloudflare spells Auto as a TTL of 1, which its cached records carry back.
    let ttl = form
        .ttl
        .filter(|ttl| *ttl > 0 && !proxied && !(cloudflare && *ttl == 1));
    if let (Some(kind), Some(ttl)) = (kind, ttl) {
        let (min, max) = kind.ttl_range();
        if ttl < min {
            invalid!(ttl => format!("The minimum TTL for this provider is {min} seconds."));
        }
        if max.is_some_and(|max| ttl > max) {
            invalid!(ttl => format!("The maximum TTL for this provider is {} seconds.", max.unwrap_or_default()));
        }
    }

    let typed = form.name.trim().trim_end_matches('.');
    let (lower, apex) = (typed.to_ascii_lowercase(), zone.name.to_ascii_lowercase());
    let name = if typed.is_empty() || typed == "@" || lower == apex {
        zone.name.clone()
    } else if lower.ends_with(&format!(".{apex}")) {
        typed.to_string()
    } else {
        format!("{typed}.{}", zone.name)
    };

    Ok(dns::RecordInput {
        record_type: form.record_type.clone(),
        name,
        content: form.content.trim().to_string(),
        ttl,
        proxied,
    })
}

/// Providers rewrite ids and values, so the cache is re-read after every change.
pub(crate) async fn refreshed(zone: &mut DnsZone, client: &dyn dns::Provider, done: &str) -> laravel::Result<Redirect> {
    let status = match actions::dns::sync_records(zone, client).await? {
        Ok(_) => done.to_string(),
        Err(error) => format!("{done} Refreshing the list failed. {error}"),
    };

    Ok(Redirect::back().with("status", status))
}
