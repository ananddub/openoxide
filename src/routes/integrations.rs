use laravel::prelude::*;
use laravel::routing::resource;

use crate::http::handlers::{
    destinations, dns_providers, dns_record_batches, dns_record_syncs, dns_records, dns_zone_syncs, dns_zones,
    git_provider_oauth, git_providers, mail_providers, notification_channels, registries, vault_providers,
};
use crate::routes::{connection_test_limit, git_listing_limit};

pub fn routes(route: &mut Router) {
    resource!(destinations);
    route
        .post("/destinations/test", destinations::test_raw)
        .middleware(connection_test_limit());
    route
        .post("/destinations/{destination}/test", destinations::test_saved)
        .middleware(connection_test_limit());

    resource!(vault_providers);
    route
        .post("/vault-providers/test", vault_providers::test_raw)
        .middleware(connection_test_limit());
    route
        .post("/vault-providers/{vault_provider}/test", vault_providers::test_saved)
        .middleware(connection_test_limit());

    resource!(dns_providers);
    route
        .post("/dns-providers/test", dns_providers::test_raw)
        .middleware(connection_test_limit());
    route
        .post("/dns-providers/{dns_provider}/test", dns_providers::test_saved)
        .middleware(connection_test_limit());
    route.post("/dns-providers/{dns_provider}/sync", dns_zone_syncs::store);
    resource!(dns_zones);
    route.post("/dns-zones/{dns_zone}/sync", dns_record_syncs::store);
    route.post("/dns-zones/{dns_zone}/records", dns_records::store);
    route.delete("/dns-zones/{dns_zone}/records", dns_record_batches::destroy);
    route.patch("/dns-records/{dns_record}", dns_records::update);
    route.delete("/dns-records/{dns_record}", dns_records::destroy);

    resource!(registries);
    route
        .post("/registries/test", registries::test_raw)
        .middleware(connection_test_limit());
    route
        .post("/registries/{registry}/test", registries::test_saved)
        .middleware(connection_test_limit());

    resource!(git_providers);
    route
        .post("/git-providers/test", git_providers::test_raw)
        .middleware(connection_test_limit());
    route.get(
        "/git-providers/github/manifest/callback",
        git_providers::github_manifest_callback,
    );
    route.get(git_provider_oauth::CALLBACK_PATH, git_provider_oauth::store);
    route.get(
        "/git-providers/{git_provider}/oauth/authorize",
        git_provider_oauth::create,
    );
    route
        .post(
            "/git-providers/{git_provider}/oauth/refresh",
            git_provider_oauth::update,
        )
        .middleware(connection_test_limit());
    route
        .post("/git-providers/{git_provider}/test", git_providers::test_saved)
        .middleware(connection_test_limit());
    route
        .get("/git-providers/{git_provider}/repos", git_providers::repos)
        .middleware(git_listing_limit());
    route
        .get("/git-providers/{git_provider}/branches", git_providers::branches)
        .middleware(git_listing_limit());

    resource!(mail_providers);
    route
        .post("/mail-providers/test", mail_providers::test_raw)
        .middleware(connection_test_limit());
    route
        .post("/mail-providers/{mail_provider}/test", mail_providers::test_saved)
        .middleware(connection_test_limit());

    resource!(notification_channels);
    route
        .post("/notification-channels/test", notification_channels::test_raw)
        .middleware(connection_test_limit());
    route
        .post(
            "/notification-channels/{notification_channel}/test",
            notification_channels::test_saved,
        )
        .middleware(connection_test_limit());
}
