use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::prelude::*;
use serde::Serialize;

use crate::http::dto::services::ValidateServiceDomain;
use crate::models::{Server, ServerPolicy, Service, ServicePolicy, User};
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

    Ok(Json(assess(&form.host, &resolved, expected)))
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

fn assess(host: &str, resolved: &[IpAddr], expected: Option<Ipv4Addr>) -> DomainValidation {
    let resolved_ips: Vec<String> = resolved.iter().map(IpAddr::to_string).collect();
    let expected_ip = expected.map(|ip| ip.to_string());

    let (valid, message) = if resolved.is_empty() {
        (false, format!("{host} does not resolve to any IP address yet."))
    } else if let Some(expected) = expected {
        if resolved.contains(&IpAddr::V4(expected)) {
            (true, format!("{host} resolves to {expected}, this server's public IP."))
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
