pub mod api;
pub mod channels;
pub mod infrastructure;
pub mod integrations;
pub mod projects;
pub mod settings;
pub mod web;

use laravel::http::middleware::Throttle;

// Per user. Each of these starts work on a remote host or calls out to a third party...
fn deploy_limit() -> Throttle {
    Throttle::per_minute(30).bucket("deploy")
}

fn setup_limit() -> Throttle {
    Throttle::per_minute(10).bucket("server-setup")
}

fn connection_test_limit() -> Throttle {
    Throttle::per_minute(30).bucket("connection-test")
}

fn git_listing_limit() -> Throttle {
    Throttle::per_minute(60).bucket("git-listing")
}

// Per address: deliveries are unauthenticated until their signature is checked.
fn webhook_limit() -> Throttle {
    Throttle::per_minute(120).bucket("webhook")
}

fn backup_limit() -> Throttle {
    Throttle::per_minute(10).bucket("backup")
}

fn backup_listing_limit() -> Throttle {
    Throttle::per_minute(30).bucket("backup-listing")
}

fn analytics_sync_limit() -> Throttle {
    Throttle::per_minute(20).bucket("analytics-sync")
}
