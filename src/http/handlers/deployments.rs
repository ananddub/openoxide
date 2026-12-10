use laravel::auth::Authenticated;
use laravel::db;
use laravel::http::{Json, Query, StatusCode};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions;
use crate::http::dto::deployments::{
    DeployInput, DeploymentHistoryQuery, DeploymentOperation, DeploymentSummary, ListDeploymentsQuery,
};
use crate::http::dto::errors::ApiError;
use crate::http::dto::pagination::{ResultList, page_size};
use crate::models::{Deployment, Project, Service, ServicePolicy, User};

fn owned_by(user: &User) -> db::Builder<Deployment> {
    Deployment::query().has_where(
        Deployment::service,
        Service::project.exists_where(Project::user_id.eq(user.id)),
    )
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Query(q): Query<DeploymentHistoryQuery>,
) -> laravel::Result<Page> {
    let mut query = owned_by(&user);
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
            deployments => page.into_items(),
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
            deployment => deployment,
            done => done,
        },
    ))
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

pub async fn api_cancel(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
) -> laravel::Result<Json<DeploymentOperation>> {
    let deployment = owned_by(&user)
        .filter(Deployment::id.eq(id))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;
    let service = Service::query().find_or_fail(deployment.service_id).await?;

    let deployment = actions::deployments::cancel(&user, &service, deployment.id).await?;

    Ok(Json(DeploymentOperation::from(deployment)))
}

pub async fn api_list(
    Authenticated(user): Authenticated<User>,
    Query(q): Query<ListDeploymentsQuery>,
) -> laravel::Result<Json<ResultList<DeploymentSummary>>> {
    let mut query = owned_by(&user);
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
        .filter(Deployment::id.eq(id))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;

    Ok(Json(DeploymentOperation::from(deployment)))
}

pub async fn api_deploy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(input): Valid<DeployInput>,
) -> laravel::Result<(StatusCode, Json<DeploymentOperation>)> {
    let service = Service::query()
        .filter(Service::id.eq(id))
        .filter(Service::project.exists_where(Project::user_id.eq(user.id)))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;

    let deployment = actions::deployments::start(&user, &service, input.request_id.as_deref()).await?;

    Ok((StatusCode::ACCEPTED, Json(DeploymentOperation::from(deployment))))
}
