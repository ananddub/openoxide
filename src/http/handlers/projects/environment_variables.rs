use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::dto::environments::SaveEnvironmentVariables;
use crate::http::handlers::projects;
use crate::models::{Environment, EnvironmentPolicy, User};
use crate::services::vault;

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
    if let Some(env_vars) = form.env_vars.as_deref()
        && let Err(error) = vault::check_references(user.id, env_vars).await
    {
        invalid!(env_vars => error);
    }

    update!(environment {
        env_vars_encrypted: form.env_vars.as_deref(),
    })
    .await?;

    Ok(redirect!(projects::show, environment.project_id).with("status", "Environment variables saved."))
}
