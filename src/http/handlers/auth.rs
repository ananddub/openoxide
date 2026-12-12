use laravel::auth::Auth;
use laravel::http::StatusCode;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

use crate::events::AuditRecorded;
use crate::http::dto::auth::{LoginForm, RegisterForm};
use crate::http::dto::errors::ApiError;
use crate::http::handlers::projects;
use crate::models::User;

#[laravel::auth::page(login)]
pub async fn show_login() -> laravel::Result<Page> {
    Ok(inertia::render(
        "auth/Login",
        props! { "canRegister" => registration_open().await? },
    ))
}

pub async fn login(auth: Auth<User>, form: ValidRequest<LoginForm>) -> laravel::Result<Redirect> {
    let limit = Limit::per_minute(5);
    let key = format!("login:{}|{}", form.email.to_lowercase(), form.request().ip());

    rate_limit::check(&key, limit).await??;

    if let Err(error) = auth.attempt(&form.email, &form.password).remember(form.remember).await {
        rate_limit::hit(&key, limit).await?;
        return Err(error);
    }

    rate_limit::clear(&key).await?;

    Ok(Redirect::intended(projects::index, ()))
}

/// Public registration only bootstraps the first account.
async fn registration_open() -> laravel::Result<bool> {
    Ok(User::query().count().await? == 0)
}

pub async fn show_register() -> laravel::Result<Response> {
    if !registration_open().await? {
        return Ok(redirect!(show_login).into_response());
    }

    Ok(inertia::render("auth/Register", props! {}).into_response())
}

pub async fn register(auth: Auth<User>, Valid(form): Valid<RegisterForm>) -> laravel::Result<Redirect> {
    if !registration_open().await? {
        return Err(ApiError::response(
            StatusCode::FORBIDDEN,
            "registration_closed",
            "Registration is closed.",
        ));
    }

    let user = create!(User {
        name: &form.name,
        email: &form.email,
        password: &form.password,
    })
    .await?;

    auth.login(&user).await?;

    AuditRecorded::emit(&user, "auth.registered", "access", "user", Some(&user.email), None).await;

    Ok(redirect!(projects::index))
}

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();

    Ok(redirect!(show_login))
}
