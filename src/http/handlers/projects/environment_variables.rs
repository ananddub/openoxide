use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::http::dto::environments::{EnvironmentSecrets, SaveEnvironmentVariables};
use crate::http::handlers::projects;
use crate::models::{Environment, EnvironmentPolicy, User};
use crate::services::vault;

pub async fn show(
    Authenticated(user): Authenticated<User>,
    environment: Environment,
) -> laravel::Result<Json<EnvironmentSecrets>> {
    let environment = Environment::query()
        .with(Environment::project)
        .find_or_fail(environment.id)
        .await?;
    user.authorize(EnvironmentPolicy::update, &environment).await?;

    Ok(Json(EnvironmentSecrets {
        env_vars: environment
            .env_vars_encrypted
            .as_ref()
            .map(|value| value.to_string())
            .unwrap_or_default(),
    }))
}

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
