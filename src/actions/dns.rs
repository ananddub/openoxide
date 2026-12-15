use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, update};

use crate::models::{DnsProvider, DnsRecord, DnsZone};

/// Mirrors the provider's zones locally and returns how many there are.
pub async fn sync_zones(
    provider: &mut DnsProvider,
    client: &dyn dns::Provider,
) -> laravel::Result<Result<usize, String>> {
    let listed = client.list_zones().await;
    // Listing zones needs working credentials, so it doubles as a connection test.
    let status = if listed.is_ok() { "succeeded" } else { "failed" };
    update!(provider {
        last_test_status: Some(status.to_string()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;
    let remote = match listed {
        Ok(zones) => zones,
        Err(error) => return Ok(Err(error.to_string())),
    };
    let count = remote.len();
    db::transaction(async |_| {
        let mut cached: HashMap<String, DnsZone> = DnsZone::query()
            .filter(DnsZone::dns_provider_id.eq(provider.id))
            .get()
            .await?
            .into_iter()
            .map(|zone| (zone.zone_id.clone(), zone))
            .collect();

        for zone in &remote {
            match cached.remove(&zone.id) {
                Some(existing) if existing.name == zone.name => {}
                Some(mut existing) => update!(existing { name: &zone.name }).await?,
                None => {
                    create!(DnsZone {
                        dns_provider_id: provider.id,
                        zone_id: &zone.id,
                        name: &zone.name,
                    })
                    .await?;
                }
            }
        }
        let gone: Vec<u64> = cached.into_values().map(|zone| zone.id).collect();
        if !gone.is_empty() {
            DnsZone::query().filter(DnsZone::id.is_in(&gone)).delete().await?;
        }
        Ok(())
    })
    .await?;

    Ok(Ok(count))
}

/// Mirrors a zone's records locally and returns how many there are.
pub async fn sync_records(zone: &mut DnsZone, client: &dyn dns::Provider) -> laravel::Result<Result<usize, String>> {
    let remote = match client.list_records(&zone.zone_id).await {
        Ok(records) => records,
        Err(error) => return Ok(Err(error.to_string())),
    };
    let count = remote.len();
    db::transaction(async |_| {
        let mut cached: HashMap<String, DnsRecord> = DnsRecord::query()
            .filter(DnsRecord::dns_zone_id.eq(zone.id))
            .get()
            .await?
            .into_iter()
            .map(|record| (record.provider_record_id.clone(), record))
            .collect();

        for record in &remote {
            let proxied = record.proxied.unwrap_or(false);
            let ttl = i64::from(record.ttl);
            match cached.remove(&record.id) {
                Some(existing)
                    if existing.name == record.name
                        && existing.record_type == record.record_type
                        && existing.content == record.content
                        && existing.ttl == ttl
                        && existing.proxied == proxied
                        && existing.note == record.note => {}
                Some(mut existing) => {
                    update!(existing {
                        name: &record.name,
                        record_type: &record.record_type,
                        content: &record.content,
                        ttl: ttl,
                        proxied: proxied,
                        note: record.note.clone(),
                    })
                    .await?;
                }
                None => {
                    create!(DnsRecord {
                        dns_zone_id: zone.id,
                        provider_record_id: &record.id,
                        name: &record.name,
                        record_type: &record.record_type,
                        content: &record.content,
                        ttl: ttl,
                        proxied: proxied,
                        note: record.note.clone(),
                    })
                    .await?;
                }
            }
        }
        let gone: Vec<u64> = cached.into_values().map(|record| record.id).collect();
        if !gone.is_empty() {
            DnsRecord::query().filter(DnsRecord::id.is_in(&gone)).delete().await?;
        }
        update!(zone {
            last_synced_at: Some(laravel::now())
        })
        .await
    })
    .await?;

    Ok(Ok(count))
}
