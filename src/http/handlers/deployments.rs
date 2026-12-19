use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Json, Query, StatusCode};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions;
use crate::events::{AuditRecorded, DashboardInvalidated, DashboardScope};
use crate::http::dto::deployments::{
    ClearDeploymentsQuery, DeleteDeployments, DeployInput, DeploymentHistoryQuery, DeploymentLogQuery,
    DeploymentOperation, DeploymentSummary, ListDeploymentsQuery,
};
use crate::http::dto::errors::ApiError;
use crate::http::dto::pagination::{ResultList, page_size};
use crate::models::{Deployment, Project, Service, ServicePolicy, User, Workspace};
use crate::services::log_files;

async fn owned_by(user: &User) -> laravel::Result<db::Builder<Deployment>> {
    let scope = Workspace::active(user).await?.scope();

    Ok(Deployment::query().has_where(
        Deployment::service,
        Service::project.exists_where(crate::in_workspace!(Project, scope)),
    ))
}

/// The deployments as JSON with each log file's text under `logs`.
pub async fn with_logs(deployments: Vec<Deployment>) -> Vec<serde_json::Value> {
    let mut values = Vec::with_capacity(deployments.len());
    for deployment in &deployments {
        values.push(log_files::embed(deployment, "logs", deployment.log_path.as_deref()).await);
    }
    values
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(q): Query<DeploymentHistoryQuery>,
) -> laravel::Result<Page> {
    let mut query = owned_by(&user).await?;
    if let Some(status) = q.status {
        query = query.filter(Deployment::status.eq(status));
    }
    if let Some(kind) = q.kind {
        query = query.has_where(Deployment::service, Service::kind.eq(kind));
    }

    let page = query
        .with(Deployment::service)
        .order_by(Deployment::id.desc())
        .cursor_paginate(50)
        .cursor(q.page_token.as_deref())
        .await?;
    let next_page_token = page.next_cursor().map(|cursor| cursor.to_string());

    Ok(inertia::render(
        "Deployments",
        props! {
            deployments => with_logs(page.into_items()).await,
            nextPageToken => next_page_token,
            isFirstPage => q.page_token.is_none(),
            filters => props! { status => q.status, kind => q.kind },
        },
    ))
}

pub async fn show(Authenticated(user): Authenticated<User>, deployment: Deployment) -> laravel::Result<Page> {
    let deployment = Deployment::query()
        .with(Deployment::service)
        .find_or_fail(deployment.id)
        .await?;

    let service = Service::query()
        .with(Service::project)
        .find_or_fail(deployment.service_id)
        .await?;
    user.authorize(ServicePolicy::view, &service).await?;

    let done = deployment.status.is_finished();

    Ok(inertia::render(
        "DeploymentShow",
        props! {
            deployment => log_files::embed(&deployment, "logs", deployment.log_path.as_deref()).await,
            done => done,
        },
    ))
}

/// The log text past byte `from`, so a follower fetches only what is new.
pub async fn logs(
    Authenticated(user): Authenticated<User>,
    deployment: Deployment,
    Query(q): Query<DeploymentLogQuery>,
) -> laravel::Result<Json<serde_json::Value>> {
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(deployment.service_id)
        .await?;
    user.authorize(ServicePolicy::view, &service).await?;

    let deployment = Deployment::query().find_or_fail(deployment.id).await?;
    let (text, offset) = log_files::read_from(deployment.log_path.as_deref(), q.from.unwrap_or(0)).await;
    Ok(Json(serde_json::json!({
        "text": text,
        "offset": offset,
        "done": deployment.status.is_finished(),
    })))
}

pub async fn deploy(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(input): Valid<DeployInput>,
) -> laravel::Result<Redirect> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;

    let deployment = actions::deployments::start(&user, &service, input.request_id.as_deref()).await?;

    Ok(Redirect::back().with("status", format!("Deployment #{} queued.", deployment.id)))
}

pub async fn cancel(Authenticated(user): Authenticated<User>, deployment: Deployment) -> laravel::Result<Redirect> {
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(deployment.service_id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;

    actions::deployments::cancel(&user, &service, deployment.id).await?;

    Ok(Redirect::back().with("status", "Deployment cancelled."))
}

/// Active deployments are kept unless `force` cancels them first.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    deployment: Deployment,
    Query(q): Query<ClearDeploymentsQuery>,
) -> laravel::Result<Redirect> {
    let service = Service::query()
        .with(Service::project)
        .find_or_fail(deployment.service_id)
        .await?;
    user.authorize(ServicePolicy::update, &service).await?;

    let deployment = Deployment::query().find_or_fail(deployment.id).await?;
    if !deployment.status.is_finished() {
        if !q.force.unwrap_or(false) {
            return Err(ApiError::response(
                StatusCode::CONFLICT,
                "deployment_active",
                "Cancel the deployment before deleting it.",
            ));
        }
        actions::deployments::cancel(&user, &service, deployment.id).await?;
    }
    let log_path = deployment.log_path.clone();
    deployment.delete().await?;
    log_files::delete(log_path.as_deref()).await;

    record_deleted(&user, 1, 0, Some(&service)).await;

    Ok(Redirect::back().with("status", "Deployment deleted."))
}

pub async fn destroy_many(
    Authenticated(user): Authenticated<User>,
    Query(q): Query<ClearDeploymentsQuery>,
    Valid(form): Valid<DeleteDeployments>,
) -> laravel::Result<Redirect> {
    let owned = owned_by(&user)
        .await?
        .filter(Deployment::id.is_in(&form.ids))
        .with(Deployment::service)
        .get()
        .await?;
    if owned.is_empty() {
        return Err(ApiError::not_found());
    }

    let force = q.force.unwrap_or(false);
    let mut deleted = 0;
    let mut skipped = 0;
    for deployment in owned {
        if !deployment.status.is_finished() {
            if !force {
                skipped += 1;
                continue;
            }
            actions::deployments::cancel(&user, &deployment.service, deployment.id).await?;
        }
        let log_path = deployment.log_path.clone();
        deployment.delete().await?;
        log_files::delete(log_path.as_deref()).await;
        deleted += 1;
    }

    record_deleted(&user, deleted, skipped, None).await;

    let status = match skipped {
        0 => format!("Deleted {deleted} deployments."),
        _ => format!("Deleted {deleted} deployments; {skipped} active kept."),
    };
    Ok(Redirect::back().with("status", status))
}

async fn record_deleted(user: &User, deleted: usize, skipped: usize, service: Option<&Service>) {
    let mut event = DashboardInvalidated::new(user.id, DashboardScope::Deployments, None);
    if let Some(service) = service {
        event = event.for_project(service.project_id).for_service(service.id);
    }
    event.after_commit().await;

    AuditRecorded::emit(
        user,
        "deployment.deleted",
        "deployments",
        "service",
        service.map(|service| service.name.as_str()),
        Some(&format!("{deleted} deleted, {skipped} active kept")),
    )
    .await;
}

pub async fn api_cancel(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Json<DeploymentOperation>> {
    let deployment = owned_by(&user)
        .await?
        .filter(Deployment::id.eq(id))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;
    let service = Service::query().find_or_fail(deployment.service_id).await?;

    let deployment = actions::deployments::cancel(&user, &service, deployment.id).await?;

    Ok(Json(DeploymentOperation::load(deployment).await))
}

pub async fn api_list(
    Authenticated(user): Authenticated<User>,
    Query(q): Query<ListDeploymentsQuery>,
) -> laravel::Result<Json<ResultList<DeploymentSummary>>> {
    let mut query = owned_by(&user).await?;
    if let Some(service_id) = q.service_id {
        query = query.filter(Deployment::service_id.eq(service_id));
    }
    if let Some(status) = q.status {
        query = query.filter(Deployment::status.eq(status));
    }

    let page = query
        .order_by(Deployment::id.desc())
        .cursor_paginate(page_size(q.max_page_size))
        .cursor(q.page_token.as_deref())
        .await?;
    Ok(Json(ResultList::from_page(page)))
}

pub async fn api_get(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Json<DeploymentOperation>> {
    let deployment = owned_by(&user)
        .await?
        .filter(Deployment::id.eq(id))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;

    Ok(Json(DeploymentOperation::load(deployment).await))
}

pub async fn api_deploy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<DeployInput>,
) -> laravel::Result<(StatusCode, Json<DeploymentOperation>)> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let service = Service::query()
        .filter(Service::id.eq(id))
        .filter(Service::project.exists_where(crate::in_workspace!(Project, scope)))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;

    let deployment = actions::deployments::start(&user, &service, input.request_id.as_deref()).await?;

    Ok((StatusCode::ACCEPTED, Json(DeploymentOperation::load(deployment).await)))
}
