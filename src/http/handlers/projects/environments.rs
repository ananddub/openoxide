use laravel::auth::Authenticated;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::environments::SaveEnvironment;
use crate::http::handlers::projects;
use crate::models::{Environment, EnvironmentPolicy, Project, ProjectPolicy, Service, User};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    project: Project,
    Valid(form): Valid<SaveEnvironment>,
) -> laravel::Result<Redirect> {
    user.authorize(ProjectPolicy::update, &project).await?;

    let name = form.name.as_str();
    create!(Environment {
        project_id: project.id,
        name: name,
        description: form.description.as_deref(),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "environment.created",
        "deployments",
        "environment",
        Some(name),
        None,
    )
    .await;

    Ok(redirect!(projects::show, &project).with("status", "Environment created."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, environment: Environment) -> laravel::Result<Redirect> {
    let env = Environment::query()
        .with(Environment::project)
        .find_or_fail(environment.id)
        .await?;
    user.authorize(EnvironmentPolicy::delete, &env).await?;

    let project_id = env.project_id;
    let env_name = env.name.clone();
    let siblings = Environment::query()
        .filter(Environment::project_id.eq(project_id))
        .count()
        .await?;
    if siblings <= 1 {
        invalid!(environment => "A project needs at least one environment.");
    }
    let services = Service::query()
        .filter(Service::environment_id.eq(Some(env.id)))
        .count()
        .await?;
    if services > 0 {
        invalid!(environment => format!("Move or delete the {services} service(s) in this environment first."));
    }
    env.delete().await?;

    AuditRecorded::emit(
        &user,
        "environment.deleted",
        "deployments",
        "environment",
        Some(&env_name),
        None,
    )
    .await;

    Ok(redirect!(projects::show, project_id).with("status", "Environment deleted."))
}
