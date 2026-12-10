use laravel::prelude::*;

use crate::actions;
use crate::models::{Deployment, Service, ServicePolicy, User};

pub async fn store(Authenticated(user): Authenticated<User>, deployment: Deployment) -> laravel::Result<Redirect> {
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(deployment.service_id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;

    let rollback = actions::deployments::rollback(&user, &service, &deployment).await?;

    Ok(Redirect::back().with(
        "status",
        format!("Rollback to deployment #{} queued as #{}.", deployment.id, rollback.id),
    ))
}
