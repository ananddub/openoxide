use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::PreventRequestForgery;
use laravel::prelude::*;

use crate::http::handlers::{auth, password_resets, webhooks, welcome};
use crate::routes::webhook_limit;

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);
    route.redirect("/dashboard", "/projects");
    route.redirect("/overview", "/projects");
    // Authenticated by the payload's signature or token rather than a session.
    route
        .post("/webhooks/github", webhooks::github)
        .middleware(webhook_limit())
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/webhooks/gitlab", webhooks::gitlab)
        .middleware(webhook_limit())
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/webhooks/gitea", webhooks::gitea)
        .middleware(webhook_limit())
        .without_middleware::<PreventRequestForgery>();
    route
        .post("/webhooks/bitbucket", webhooks::bitbucket)
        .middleware(webhook_limit())
        .without_middleware::<PreventRequestForgery>();

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::show_login);
        route.post("/login", auth::login);
        route.get("/register", auth::show_register);
        route.post("/register", auth::register);
        route.get("/forgot-password", password_resets::create);
        route.post("/forgot-password", password_resets::store);
        route.get("/reset-password/{token}", password_resets::edit);
        route.post("/reset-password", password_resets::update);
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", auth::logout);

        super::projects::routes(route);
        super::infrastructure::routes(route);
        super::integrations::routes(route);
        super::settings::routes(route);

        #[cfg(debug_assertions)]
        {
            use crate::http::handlers::dev_db;
            route.get("/dev/db", dev_db::index);
            route.get("/dev/db/tables/{name}", dev_db::show);
            route.post("/dev/db/query", dev_db::query);
        }
    });

    route
        .fallback(async || laravel::abort(404))
        .without_middleware::<PreventRequestForgery>();
}
