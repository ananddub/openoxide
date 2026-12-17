use laravel::foundation::ApplicationBuilder;
use laravel::head::Head;
use laravel::prelude::*;
use laravel::{Application, inertia, model};

use crate::actions::system_update;
use crate::http::dto::errors::ApiError;
use crate::http::middleware::{
    EncryptHistoryOnHttps, HandleInertiaRequests, StrictTransportSecurity, cache_build_assets, compress_build_assets,
    reverb_proxy, security_headers, update_hold, vite_proxy,
};
use crate::models::User;
use crate::routes;
use crate::services::agent::{self, AgentRegistry};
use crate::services::containers::{self, SshPublishers};
use crate::services::dns::Dns;
use crate::services::update::{self, release};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_config(|config, env| crate::config::broadcasting::use_internal_reverb(config, env))
        .with_services(|app| {
            app.instance(AgentRegistry::default());
            app.instance(Dns::default());
            app.instance(SshPublishers::default());
        })
        .with_ticks(|ticks, _| {
            ticks
                .every(30.seconds(), agent::record_panel_start)
                .name("agent-panel-started")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), maintain_agent_links)
                .name("agent-grpc-links")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.seconds(), containers::publish_over_ssh)
                .name("container-usage-ssh")
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), check_for_updates)
                .name("update-check")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(10.seconds(), system_update::finish_agents)
                .name("update-agents")
                .when(|host| host.is_server());
        })
        .with_errors(|errors, _| ApiError::register(errors))
        .with_head(|head, _| {
            head.defaults(
                Head::new().description("OpenOxide is a self-hosted platform to deploy apps and databases over SSH."),
            );
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            // The panel is reached by IP, localhost or any domain, so it can't pin Host to APP_URL.
            middleware.trust_hosts(["*"]);
            // Set where a tunnel or reverse proxy fronts the panel, so redirects keep its https scheme.
            if let Ok(proxies) = std::env::var("OPENOXIDE_TRUST_PROXIES") {
                if let Err(error) = middleware.try_trust_proxies(proxies.split(',')) {
                    tracing::warn!(%error, "Ignoring OPENOXIDE_TRUST_PROXIES");
                }
            }
            middleware.append(laravel::http::layer(compress_build_assets()));
            middleware.append(laravel::http::layer(axum::middleware::from_fn(cache_build_assets)));
            middleware.append(laravel::http::layer(axum::middleware::from_fn(security_headers)));
            middleware.append(laravel::http::layer(axum::middleware::from_fn(update_hold)));
            middleware.append(laravel::http::layer(axum::middleware::from_fn(reverb_proxy)));
            middleware.append(laravel::http::layer(axum::middleware::from_fn(vite_proxy)));
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
                web.append(EncryptHistoryOnHttps);
                web.append(StrictTransportSecurity);
            });
        })
}

/// Hosts write to the database once connected, so their links wait out an unproven update.
async fn maintain_agent_links() -> laravel::Result<()> {
    if update::store().is_held() {
        return Ok(());
    }
    agent::grpc::maintain().await
}

/// Skipped without a signing key, since nothing fetched could be trusted.
async fn check_for_updates() -> laravel::Result<()> {
    if release::public_key().is_some() {
        release::refresh().await?;
    }
    Ok(())
}

pub fn create() -> Application {
    configure().create()
}
