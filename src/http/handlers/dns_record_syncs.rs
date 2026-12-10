use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions;
use crate::models::{DnsProvider, DnsProviderPolicy, DnsZone, User};
use crate::services::dns::Dns;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut dns_zone: DnsZone,
    gateway: Inject<Dns>,
) -> laravel::Result<Redirect> {
    let provider = DnsProvider::find_or_fail(dns_zone.dns_provider_id).await?;
    user.authorize(DnsProviderPolicy::update, &provider).await?;

    let result = match gateway.client(&provider) {
        Ok(client) => actions::dns::sync_records(&mut dns_zone, client.as_ref()).await?,
        Err(error) => Err(error.to_string()),
    };
    let status = match result {
        Ok(count) => format!("Synced {count} records."),
        Err(error) => format!("Record sync failed. {error}"),
    };

    Ok(Redirect::back().with("status", status))
}
