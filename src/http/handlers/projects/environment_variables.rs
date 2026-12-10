use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;

use crate::http::dto::environments::SaveEnvironmentVariables;
use crate::http::handlers::projects;
use crate::models::{Environment, EnvironmentPolicy, User};

pub async fn update(
    Authenticated(user): Authenticated<User>,
    environment: Environment,
    Valid(form): Valid<SaveEnvironmentVariables>,
) -> laravel::Result<Redirect> {
    let mut environment = Environment::query()
        .with(Environment::project)
        .find_or_fail(environment.id)
        .await?;
    user.authorize(EnvironmentPolicy::update, &environment).await?;

    update!(environment {
        env_vars_encrypted: form.env_vars.as_deref(),
    })
    .await?;

    Ok(redirect!(projects::show, environment.project_id).with("status", "Environment variables saved."))
}
