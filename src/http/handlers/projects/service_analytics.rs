use laravel::auth::Authenticated;
use laravel::http::{Json, Query};
use laravel::model::update as update_model;
use laravel::prelude::*;
use serde::Serialize;

use crate::events::AuditRecorded;
use crate::http::dto::schedules::SetEnabled;
use crate::http::handlers::projects::services;
use crate::models::{Service, ServicePolicy, User};
use crate::services::analytics::report::{self, Range, Report};

#[laravel::query]
pub struct AnalyticsQuery {
    pub range: Option<Range>,
}

#[derive(Serialize)]
pub struct AnalyticsView {
    pub enabled: bool,
    #[serde(flatten)]
    pub report: Option<Report>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Query(query): Query<AnalyticsQuery>,
) -> laravel::Result<Json<AnalyticsView>> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::view, &service).await?;

    let report = if service.analytics_enabled {
        Some(report::build(service.id, query.range.unwrap_or_default()).await?)
    } else {
        None
    };

    Ok(Json(AnalyticsView {
        enabled: service.analytics_enabled,
        report,
    }))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SetEnabled>,
) -> laravel::Result<Redirect> {
    let mut service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;

    if form.enabled != service.analytics_enabled {
        update_model!(service {
            analytics_enabled: form.enabled,
            analytics_enabled_at: form.enabled.then(laravel::now),
        })
        .await?;

        AuditRecorded::emit(
            &user,
            "service.updated",
            "deployments",
            "service",
            Some(&service.name),
            None,
        )
        .await;
    }

    let status = if form.enabled {
        "Analytics enabled."
    } else {
        "Analytics disabled."
    };
    Ok(redirect!(services::show, &service).with("status", status))
}
