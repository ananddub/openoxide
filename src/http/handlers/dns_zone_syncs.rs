use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions;
use crate::models::{DnsProvider, DnsProviderPolicy, User};
use crate::services::dns::Dns;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut dns_provider: DnsProvider,
    gateway: Inject<Dns>,
) -> laravel::Result<Redirect> {
    user.authorize(DnsProviderPolicy::update, &dns_provider).await?;

    let result = match gateway.client(&dns_provider) {
        Ok(client) => actions::dns::sync_zones(&mut dns_provider, client.as_ref()).await?,
        Err(error) => Err(error.to_string()),
    };
    let status = match result {
        Ok(count) => format!("Synced {count} zones."),
        Err(error) => format!("Zone sync failed. {error}"),
    };

    Ok(Redirect::back().with("status", status))
}
