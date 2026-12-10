use minijinja::{Environment, Value, context};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

use crate::utils::builder::errors::AdapterError;
use crate::utils::builder::repository::EnvRepository;

pub fn generate_env_app(
    db_env: String,
    db_project: String,
    db_app: String,
) -> Result<BTreeMap<String, String>, AdapterError> {
    let map: HashMap<String, String> = convert_env_to_map(&db_env);
    let pro_env = fix_env(
        context! {
            enviroment => map,
            ENVIROMENT => map
        },
        "project_env",
        &db_project,
    )?;
    let pro_map: HashMap<String, String> = convert_env_to_map(&pro_env);
    let app_env = fix_env(env_project_map(map, pro_map), "env_var", &db_app)?;
    Ok(convert_env_to_btree_map(&app_env))
}

pub async fn generate_env_app_with_id(
    repository: &dyn EnvRepository,
    env_id: i64,
    pr_id: i64,
    app_id: i64,
) -> Result<HashMap<String, String>, AdapterError> {
    generate_env_service(repository, env_id, pr_id, app_id).await
}

pub async fn generate_env_compose(
    repository: &dyn EnvRepository,
    env_id: i64,
    pr_id: i64,
    compose_id: i64,
) -> Result<HashMap<String, String>, AdapterError> {
    generate_env_service(repository, env_id, pr_id, compose_id).await
}

async fn generate_env_service(
    repository: &dyn EnvRepository,
    env_id: i64,
    pr_id: i64,
    service_id: i64,
) -> Result<HashMap<String, String>, AdapterError> {
    let (env, _) = repository.environment_env(env_id).await?;
    let project = repository.project_env(pr_id).await?;
    let service = repository.service_env(service_id).await?;
    resolve_env(&env, &project, &service)
}

pub async fn generate_env_db(
    repository: &dyn EnvRepository,
    env_id: i64,
    db_env_var: &str,
) -> Result<HashMap<String, String>, AdapterError> {
    let (env, project_id) = repository.environment_env(env_id).await?;
    let project = repository.project_env(project_id).await?;
    resolve_env(&env, &project, db_env_var)
}

fn resolve_env(env: &str, project: &str, service: &str) -> Result<HashMap<String, String>, AdapterError> {
    let map = convert_env_to_map(env);
    let pro_env = fix_env(
        context! {
            enviroment => map,
            ENVIROMENT => map
        },
        "project_env",
        project,
    )?;
    let pro_map = convert_env_to_map(&pro_env);
    Ok(convert_env_to_map(&fix_env(
        env_project_map(map, pro_map),
        "env_var",
        service,
    )?))
}

fn convert_env_to_map(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, '=');
            let key = parts.next()?.trim().to_string();
            let value = parts.next()?.trim().to_string();
            Some((key, value))
        })
        .collect()
}

fn convert_env_to_btree_map(text: &str) -> BTreeMap<String, String> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, '=');
            let key = parts.next()?.trim().to_string();
            let value = parts.next()?.trim().to_string();
            Some((key, value))
        })
        .collect()
}

fn env_project_map(env: HashMap<String, String>, proj: HashMap<String, String>) -> Value {
    context! {
        enviroment => env,
        ENVIROMENT => env,
        PROJECT => proj,
        project => proj
    }
}

fn fix_env<S: Serialize>(map: S, field: &'static str, text: &str) -> Result<String, AdapterError> {
    Environment::new()
        .render_str(text, map)
        .map_err(|error| AdapterError::InvalidField {
            field,
            message: error.to_string(),
        })
}

#[cfg(test)]
#[path = "env_test.rs"]
mod tests;
