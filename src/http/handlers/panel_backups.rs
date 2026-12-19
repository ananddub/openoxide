use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::console::is_cron;
use crate::events::AuditRecorded;
use crate::http::dto::panel_backups::SavePanelBackup;
use crate::models::{Destination, PanelBackup, User, Workspace};

/// The panel's data belongs to whoever owns the installation.
pub async fn owner(user: &User) -> laravel::Result<()> {
    if !user.is_panel_admin().await? {
        return Err(laravel::abort(403));
    }
    Ok(())
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    owner(&user).await?;
    let destinations = Destination::query()
        .filter(crate::in_workspace!(Destination, scope))
        .order_by(Destination::name.asc())
        .get()
        .await?;
    let backup = PanelBackup::query().first().await?;

    Ok(inertia::render(
        "PanelBackup",
        props! {
            destinations => destinations,
            backup => backup,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SavePanelBackup>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    owner(&user).await?;
    let destination = Destination::query()
        .filter(Destination::id.eq(form.destination_id) & crate::in_workspace!(Destination, scope))
        .first()
        .await?;
    let mut errors = InvalidInput::new();
    if destination.is_none() {
        errors.add("destination_id", "Choose one of your destinations.");
    }
    if !is_cron(&form.cron_expression) {
        errors.add("cron_expression", "Enter a five-field cron expression.");
    }
    if form.include_app_key && destination.as_ref().is_some_and(|d| !d.encryption_enabled) {
        errors.add(
            "include_app_key",
            "APP_KEY is only uploaded to a destination with encryption enabled.",
        );
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    let prefix = form.prefix.as_deref().filter(|prefix| !prefix.is_empty());

    match PanelBackup::query().first().await? {
        Some(mut backup) => {
            // The last object lives in the previous destination, so restore guidance must not point at the new one.
            let last_object_key = backup
                .last_object_key
                .clone()
                .filter(|_| backup.destination_id == form.destination_id);
            update!(backup {
                last_object_key: last_object_key.as_deref(),
                user_id: user.id,
                destination_id: form.destination_id,
                prefix: prefix,
                cron_expression: &form.cron_expression,
                keep_latest: form.keep_latest,
                enabled: form.enabled,
                include_app_key: form.include_app_key,
            })
            .await?;
        }
        None => {
            create!(PanelBackup {
                user_id: user.id,
                destination_id: form.destination_id,
                prefix: prefix,
                cron_expression: &form.cron_expression,
                keep_latest: form.keep_latest,
                enabled: form.enabled,
                include_app_key: form.include_app_key,
            })
            .await?;
        }
    }

    AuditRecorded::emit(
        &user,
        "panel.backup_updated",
        "settings",
        "panel_backup",
        destination.as_ref().map(|d| d.name.as_str()),
        None,
    )
    .await;

    Ok(redirect!(show).with("status", "Panel backup saved."))
}
