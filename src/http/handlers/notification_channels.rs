use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::notifications::{
    NotificationChannelView, StoreNotificationChannel, TestNotificationChannelInput, UpdateNotificationChannel,
};
use crate::models::{NotificationChannel, NotificationChannelPolicy, User, Workspace};
use crate::services::notification_providers;
use crate::services::notifications::{self, NotificationChannelConfig};

/// Keeps blank secrets from `existing` (when its provider is unchanged), then rejects an incomplete config.
fn prepare_config(
    kind: &str,
    incoming: NotificationChannelConfig,
    existing: Option<&NotificationChannel>,
) -> laravel::Result<NotificationChannelConfig> {
    let config = match existing {
        Some(channel) if channel.kind == kind => incoming.keeping_secrets_of(&channel.config_encrypted),
        _ => incoming,
    };
    if let Err((field, message)) = notification_providers::validate(kind, &config) {
        laravel::validation::invalid!(format!("config.{field}") => message);
    }

    Ok(config)
}

async fn clear_other_defaults(default: &NotificationChannel) -> laravel::Result<()> {
    NotificationChannel::query()
        .filter(NotificationChannel::user_id.eq(default.user_id) & NotificationChannel::id.ne(default.id))
        .update()
        .is_default(false)
        .await?;

    Ok(())
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let channels = NotificationChannel::query()
        .filter(crate::in_workspace!(NotificationChannel, scope))
        .order_by(NotificationChannel::id.desc())
        .get()
        .await?;

    Ok(inertia::render(
        "Notifications",
        props! {
            channels => channels.into_iter().map(NotificationChannelView::from).collect::<Vec<_>>(),
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreNotificationChannel>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let name = form.name.as_str();
    let kind = form.kind.as_str();
    let config = prepare_config(kind, form.config, None)?;
    let summary = notifications::build_summary(kind, &config);

    let channel = create!(NotificationChannel {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        name: name,
        kind: kind,
        summary: &summary,
        config_encrypted: &config,
        is_default: form.is_default,
    })
    .await?;
    if form.is_default {
        clear_other_defaults(&channel).await?;
    }

    AuditRecorded::emit(
        &user,
        "notification.channel_created",
        "settings",
        "notification_channel",
        Some(name),
        Some(&format!("Created {kind} notification channel")),
    )
    .await;

    Ok(redirect!(index).with("status", "Notification channel added."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut channel: NotificationChannel,
    Valid(form): Valid<UpdateNotificationChannel>,
) -> laravel::Result<Redirect> {
    user.authorize(NotificationChannelPolicy::update, &channel).await?;

    let name = form.name.as_str();
    let kind = form.kind.as_str();
    let merged = prepare_config(kind, form.config, Some(&channel))?;
    let summary = notifications::build_summary(kind, &merged);

    update!(channel {
        name: name,
        kind: kind,
        summary: &summary,
        config_encrypted: &merged,
        is_default: form.is_default,
    })
    .await?;
    if form.is_default {
        clear_other_defaults(&channel).await?;
    }

    AuditRecorded::emit(
        &user,
        "notification.channel_updated",
        "settings",
        "notification_channel",
        Some(&channel.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Notification channel updated."))
}

pub async fn test_raw(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<TestNotificationChannelInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let mut config = form.config;
    if let Some(id) = form.channel_id
        && let Some(saved) = NotificationChannel::find(id).await?
    {
        user.authorize(NotificationChannelPolicy::view, &saved).await?;
        if saved.kind == form.kind {
            config = config.keeping_secrets_of(&saved.config_encrypted);
        }
    }
    let outcome = notifications::probe_channel(&form.kind, &config).await;

    Ok(Json(outcome.into()))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut channel: NotificationChannel,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(NotificationChannelPolicy::update, &channel).await?;

    let outcome = notifications::probe_channel(&channel.kind, &channel.config_encrypted).await;

    let result = ConnectionTest::from(outcome);
    update!(channel {
        last_test_status: Some(result.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(result))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    channel: NotificationChannel,
) -> laravel::Result<Redirect> {
    user.authorize(NotificationChannelPolicy::delete, &channel).await?;
    let name = channel.name.clone();
    channel.delete().await?;

    AuditRecorded::emit(
        &user,
        "notification.channel_deleted",
        "settings",
        "notification_channel",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Notification channel deleted."))
}
