use laravel::event::{Event, listener};

use crate::events::DeploymentFinished;
use crate::models::{InAppNotification, NotificationLevel};
use crate::services::notifications::{self, NotificationEvent};

#[listener]
pub async fn send_deployment_notifications(event: Event<DeploymentFinished>) {
    let subject = format!(
        "[OpenOxide] Deployment #{} {} ({})",
        event.deployment_id, event.status, event.service_name
    );

    let level = match event.status.as_str() {
        "succeeded" => NotificationLevel::Success,
        _ => NotificationLevel::Error,
    };
    InAppNotification::push(
        event.user_id,
        level,
        &format!(
            "Deployment #{} {} ({})",
            event.deployment_id, event.status, event.service_name
        ),
        &event.summary,
        Some(&format!("/services/{}", event.service_id)),
    )
    .await;
    let kind = if event.status == "succeeded" {
        NotificationEvent::AppDeploy
    } else {
        NotificationEvent::AppBuildError
    };
    let body = if event.status == "succeeded" {
        event.summary.clone()
    } else {
        notifications::deployment_alert_body(&event.summary, event.deployment_id)
    };
    notifications::dispatch_alert(event.user_id, kind, &subject, &body).await;
}
