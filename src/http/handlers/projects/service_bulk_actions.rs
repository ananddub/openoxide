use laravel::auth::Authenticated;
use laravel::http::Query;
use laravel::prelude::*;

use crate::actions;
use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::services::{BulkServiceAction, DeleteServiceQuery, DeleteServices};
use crate::http::handlers::projects::services::{ContainerOperation, load_authorized_service, operate_container};
use crate::models::{Project, Service, ServicePolicy, ServiceStatus, User, Workspace};

/// The requested services the user owns; ids of anyone else's services are ignored.
async fn owned(user: &User, ids: &[u64]) -> laravel::Result<Vec<Service>> {
    let scope = Workspace::active(user).await?.scope();
    let services = Service::query()
        .filter(Service::id.is_in(ids))
        .has_where(Service::project, crate::in_workspace!(Project, scope))
        .with(Service::project)
        .get()
        .await?;
    if services.is_empty() {
        return Err(ApiError::not_found());
    }
    Ok(services)
}

fn summary(verb: &str, done: usize, skipped: usize) -> String {
    let noun = if done == 1 { "service" } else { "services" };
    match skipped {
        0 => format!("{verb} {done} {noun}."),
        _ => format!("{verb} {done} {noun}; {skipped} skipped."),
    }
}

/// Runs one action over each service, skipping the ones that cannot take it right now.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<BulkServiceAction>,
) -> laravel::Result<Redirect> {
    let services = owned(&user, &form.ids).await?;

    let mut done = 0;
    let mut skipped = 0;
    for service in services {
        let applied = match form.action.as_str() {
            "deploy" => deploy(&user, &service).await,
            "restart" => operate(&user, &service, ContainerOperation::Restart, ServiceStatus::Running).await,
            _ => operate(&user, &service, ContainerOperation::Stop, ServiceStatus::Stopped).await,
        };
        match applied {
            Ok(()) => done += 1,
            Err(_) => skipped += 1,
        }
    }

    let verb = match form.action.as_str() {
        "deploy" => "Queued deployment of",
        "restart" => "Restarted",
        _ => "Stopped",
    };
    Ok(Redirect::back().with("status", summary(verb, done, skipped)))
}

async fn deploy(user: &User, service: &Service) -> laravel::Result<()> {
    user.authorize(ServicePolicy::update, service).await?;
    actions::deployments::start(user, service, None).await.map(drop)
}

async fn operate(
    user: &User,
    service: &Service,
    operation: ContainerOperation,
    status: ServiceStatus,
) -> laravel::Result<()> {
    let (mut service, executor) = load_authorized_service(user, service.id, ServicePolicy::update).await?;
    operate_container(&mut service, &executor, operation, status).await?;

    let action = match status {
        ServiceStatus::Stopped => "service.stopped",
        _ => "service.restarted",
    };
    AuditRecorded::emit(user, action, "deployments", "service", Some(&service.name), None).await;
    Ok(())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Query(query): Query<DeleteServiceQuery>,
    Valid(form): Valid<DeleteServices>,
) -> laravel::Result<Redirect> {
    let services = owned(&user, &form.ids).await?;

    let mut deleted = 0;
    let mut skipped = 0;
    for service in services {
        if user.authorize(ServicePolicy::delete, &service).await.is_err() {
            skipped += 1;
            continue;
        }
        let name = service.name.clone();
        match actions::services::delete(service, query.remove_volumes.unwrap_or(false)).await {
            Ok(Ok(_)) => {
                AuditRecorded::emit(&user, "service.deleted", "deployments", "service", Some(&name), None).await;
                deleted += 1;
            }
            _ => skipped += 1,
        }
    }

    Ok(Redirect::back().with("status", summary("Deleted", deleted, skipped)))
}
