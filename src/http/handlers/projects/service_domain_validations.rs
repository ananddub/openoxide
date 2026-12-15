use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::prelude::*;
use serde::Serialize;

use crate::http::dto::services::ValidateServiceDomain;
use crate::models::{DnsProvider, DnsRecord, DnsZone, Server, ServerPolicy, Service, ServicePolicy, User};
use crate::services::public_ip;

const LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Serialize)]
pub struct DomainValidation {
    pub valid: bool,
    pub resolved_ips: Vec<String>,
    pub expected_ip: Option<String>,
    pub message: String,
}

/// Checks that a host's DNS records point at the server that will serve the domain.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<ValidateServiceDomain>,
) -> laravel::Result<Json<DomainValidation>> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::view, &service).await?;

    let server = match form.server_id.or(service.server_id) {
        Some(id) => {
            let server = Server::query().find_or_fail(id).await?;
            user.authorize(ServerPolicy::view, &server).await?;
            Some(server)
        }
        None => None,
    };
    let expected = server.as_ref().and_then(public_ip::server_public_ip);
    let resolved = resolve(&form.host).await;
    let proxied = proxied_records(user.id, &form.host).await?;

    Ok(Json(assess(&form.host, &resolved, expected, &proxied)))
}

/// The user's synced records that put `host` behind Cloudflare's proxy. A CNAME is followed
/// once, to the address records it names.
async fn proxied_records(user_id: u64, host: &str) -> laravel::Result<Vec<DnsRecord>> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let providers: Vec<u64> = DnsProvider::query()
        .filter(DnsProvider::user_id.eq(user_id))
        .get()
        .await?
        .into_iter()
        .map(|provider| provider.id)
        .collect();
    let zones: Vec<u64> = DnsZone::query()
        .filter(DnsZone::dns_provider_id.is_in(&providers))
        .get()
        .await?
        .into_iter()
        .map(|zone| zone.id)
        .collect();
    let named = async |name: &str| {
        DnsRecord::query()
            .filter(DnsRecord::dns_zone_id.is_in(&zones))
            .filter(DnsRecord::name.eq(name))
            .filter(DnsRecord::record_type.is_in(["A", "AAAA", "CNAME"]))
            .get()
            .await
    };

    let mut records = named(&host).await?;
    if records.is_empty()
        && let Some((_, parent)) = host.split_once('.')
    {
        records = named(&format!("*.{parent}")).await?;
    }
    records.retain(|record| record.proxied);

    if let Some(alias) = records.iter().find(|record| record.record_type == "CNAME") {
        let targets = named(&alias.content.trim_end_matches('.').to_ascii_lowercase()).await?;
        if targets.iter().any(|record| record.record_type == "A") {
            records = targets;
        }
    }

    Ok(records)
}

async fn resolve(host: &str) -> Vec<IpAddr> {
    let lookup = tokio::time::timeout(LOOKUP_TIMEOUT, tokio::net::lookup_host((host, 80))).await;
    let mut ips: Vec<IpAddr> = match lookup {
        Ok(Ok(addresses)) => addresses.map(|address| address.ip()).collect(),
        _ => Vec::new(),
    };
    ips.sort();
    ips.dedup();
    ips
}

fn assess(host: &str, resolved: &[IpAddr], expected: Option<Ipv4Addr>, proxied: &[DnsRecord]) -> DomainValidation {
    let resolved_ips: Vec<String> = resolved.iter().map(IpAddr::to_string).collect();
    let expected_ip = expected.map(|ip| ip.to_string());

    let (valid, message) = if resolved.is_empty() {
        (false, format!("{host} does not resolve to any IP address yet."))
    } else if let Some(expected) = expected {
        if resolved.contains(&IpAddr::V4(expected)) {
            (true, format!("{host} resolves to {expected}, this server's public IP."))
        } else if resolved.iter().all(is_cloudflare) {
            assess_proxied(host, expected, proxied)
        } else {
            (
                false,
                format!(
                    "{host} resolves to {}, but this server's public IP is {expected}.",
                    resolved_ips.join(", ")
                ),
            )
        }
    } else {
        (
            false,
            format!(
                "{host} resolves to {}, but this server's public IP is unknown. Set OPENOXIDE_PUBLIC_IP or use a server with a public IPv4 host.",
                resolved_ips.join(", ")
            ),
        )
    };

    DomainValidation {
        valid,
        resolved_ips,
        expected_ip,
        message,
    }
}

/// Cloudflare answers for a proxied host, so the origin is read from the user's records instead.
fn assess_proxied(host: &str, expected: Ipv4Addr, records: &[DnsRecord]) -> (bool, String) {
    if records.is_empty() {
        return (
            false,
            format!(
                "{host} resolves to Cloudflare's proxy. Sync its zone under DNS Providers so the address behind it can be checked against {expected}."
            ),
        );
    }

    let origins: Vec<&str> = records
        .iter()
        .filter(|record| record.record_type == "A")
        .map(|record| record.content.as_str())
        .collect();
    if origins.is_empty() {
        (
            true,
            format!("{host} is proxied through Cloudflare. The address behind the proxy could not be checked."),
        )
    } else if origins.contains(&expected.to_string().as_str()) {
        (
            true,
            format!("{host} is proxied through Cloudflare to {expected}, this server's public IP."),
        )
    } else {
        (
            false,
            format!(
                "{host} is proxied through Cloudflare to {}, but this server's public IP is {expected}.",
                origins.join(", ")
            ),
        )
    }
}

/// Cloudflare's published proxy ranges (cloudflare.com/ips).
fn is_cloudflare(ip: &IpAddr) -> bool {
    const V4: [([u8; 4], u32); 15] = [
        ([173, 245, 48, 0], 20),
        ([103, 21, 244, 0], 22),
        ([103, 22, 200, 0], 22),
        ([103, 31, 4, 0], 22),
        ([141, 101, 64, 0], 18),
        ([108, 162, 192, 0], 18),
        ([190, 93, 240, 0], 20),
        ([188, 114, 96, 0], 20),
        ([197, 234, 240, 0], 22),
        ([198, 41, 128, 0], 17),
        ([162, 158, 0, 0], 15),
        ([104, 16, 0, 0], 13),
        ([104, 24, 0, 0], 14),
        ([172, 64, 0, 0], 13),
        ([131, 0, 72, 0], 22),
    ];
    // The first 32 bits and prefix length of each IPv6 range...
    const V6: [(u32, u32); 7] = [
        (0x2400_cb00, 32),
        (0x2606_4700, 32),
        (0x2803_f800, 32),
        (0x2405_b500, 32),
        (0x2405_8100, 32),
        (0x2a06_98c0, 29),
        (0x2c0f_f248, 32),
    ];
    let within = |ip: u32, network: u32, length: u32| (ip ^ network) >> (32 - length) == 0;

    match ip {
        IpAddr::V4(ip) => V4
            .iter()
            .any(|(network, length)| within(ip.to_bits(), u32::from_be_bytes(*network), *length)),
        IpAddr::V6(ip) => V6
            .iter()
            .any(|(network, length)| within((ip.to_bits() >> 96) as u32, *network, *length)),
    }
}
