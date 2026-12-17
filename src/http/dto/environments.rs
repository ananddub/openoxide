use laravel::prelude::*;
use laravel::validation::{DatabaseRules, Rule, Rules, ValidatesRequest};
use serde::Serialize;

use crate::models::Environment;

#[laravel::input]
pub struct SaveEnvironment {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(max_length(500))]
    pub description: Option<String>,
}

impl ValidatesRequest for SaveEnvironment {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        request.authenticated().await
    }

    async fn rules(&self, request: &Request, rules: Rules) -> laravel::Result<Rules> {
        let project: u64 = request.route("project").and_then(|id| id.parse().ok()).or_abort(404)?;
        let unique = Rule::unique(Environment::name)
            .filter(Environment::project_id.eq(project))
            .message("An environment with this name already exists.");

        Ok(rules.field("name", [unique]))
    }
}

#[laravel::input]
pub struct UpdateEnvironment {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(max_length(500))]
    pub description: Option<String>,
}

impl ValidatesRequest for UpdateEnvironment {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        request.authenticated().await
    }

    async fn rules(&self, request: &Request, rules: Rules) -> laravel::Result<Rules> {
        let id: u64 = request
            .route("environment")
            .and_then(|id| id.parse().ok())
            .or_abort(404)?;
        let project = Environment::find_or_fail(id).await?.project_id;
        let unique = Rule::unique(Environment::name)
            .filter(Environment::project_id.eq(project))
            .ignore(Some(id))
            .message("An environment with this name already exists.");

        Ok(rules.field("name", [unique]))
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveEnvironmentVariables {
    pub env_vars: Option<String>,
}

#[derive(Serialize)]
pub struct EnvironmentView {
    pub id: u64,
    pub project_id: u64,
    pub name: String,
    pub description: Option<String>,
    pub has_env_vars: bool,
}

/// Env vars never travel with the page; `environment_variables::show` serves them on demand.
#[derive(Serialize)]
pub struct EnvironmentSecrets {
    pub env_vars: String,
}

impl From<Environment> for EnvironmentView {
    fn from(environment: Environment) -> Self {
        Self {
            id: environment.id,
            project_id: environment.project_id,
            name: environment.name,
            description: environment.description,
            has_env_vars: environment
                .env_vars_encrypted
                .as_ref()
                .is_some_and(|value| !value.to_string().is_empty()),
        }
    }
}
