use laravel::auth::Passwords;
use laravel::hash::Password;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::ValidRequest;

use crate::http::handlers::auth;
use crate::models::User;

const SENT: &str = "If that email has an account, we've sent it a reset link.";
const NO_MAIL: &str = "This panel can't send email. Ask the administrator to run `laravel user:reset-password --email <address>` on the server.";

#[laravel::input]
#[validate(anyone)]
pub struct ForgotPassword {
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct ResetPassword {
    #[validate(required)]
    pub token: String,
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

#[laravel::query]
pub struct ResetLink {
    #[default]
    pub email: String,
}

/// The `log` mailer only writes messages to the application log, so nothing reaches an inbox.
fn mail_configured() -> bool {
    !matches!(laravel::config().mail.default.as_str(), "log" | "array")
}

pub async fn create() -> laravel::Result<Response> {
    Ok(inertia::render("auth/ForgotPassword", props! { "mail_configured" => mail_configured() }).into_response())
}

pub async fn store(passwords: Passwords<User>, form: ValidRequest<ForgotPassword>) -> laravel::Result<Redirect> {
    // The answer depends on the server's setup only, never on whether the email has an account.
    if !mail_configured() {
        return Ok(Redirect::back().with("status", NO_MAIL));
    }

    let limit = Limit::per_minute(5);
    let key = format!("forgot-password:{}", form.request().ip());
    rate_limit::check(&key, limit).await??;
    rate_limit::hit(&key, limit).await?;

    passwords.send_reset_link(&form.email).await?;

    Ok(Redirect::back().with("status", SENT))
}

#[laravel::auth::page(reset_password)]
pub async fn edit(
    passwords: Passwords<User>,
    Params(token): Params<String>,
    Query(ResetLink { email }): Query<ResetLink>,
) -> laravel::Result<Response> {
    let valid = passwords.validate(&email.to_lowercase(), &token).await?.is_some();

    Ok(inertia::render(
        "auth/ResetPassword",
        props! { "token" => token, "email" => email, "valid" => valid },
    )
    .into_response())
}

pub async fn update(passwords: Passwords<User>, Valid(form): Valid<ResetPassword>) -> laravel::Result<Redirect> {
    passwords.reset(&form.email, &form.token, &form.password).await?;

    Ok(redirect!(auth::show_login).with("status", "Your password has been reset. Sign in with the new one."))
}
