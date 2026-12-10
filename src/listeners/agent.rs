use laravel::event::{Event, listener};

use crate::events::{AgentRecovered, AgentStale};
use crate::services::notifications::{self, NotificationEvent};

#[listener]
pub async fn notify_agent_stale(event: Event<AgentStale>) {
    let subject = format!("[OpenOxide] Server {} is unreachable", event.server_name);

    notifications::dispatch_alert(event.user_id, NotificationEvent::ServerStatus, &subject, &event.reason).await;
}

#[listener]
pub async fn notify_agent_recovered(event: Event<AgentRecovered>) {
    let subject = format!("[OpenOxide] Server {} is back online", event.server_name);

    notifications::dispatch_alert(
        event.user_id,
        NotificationEvent::ServerStatus,
        &subject,
        "The agent reconnected to the panel.",
    )
    .await;
}
