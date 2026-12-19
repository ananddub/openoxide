use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, invalid};
use platform::utils::backup::database::S3Destination;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::destinations::{StoreDestination, TestDestinationInput, UpdateDestination};
use crate::models::{Destination, DestinationPolicy, PanelBackup, ServiceBackup, User, Workspace};
use crate::services::s3;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let destinations = Destination::query()
        .filter(crate::in_workspace!(Destination, scope))
        .order_by(Destination::id.desc())
        .get()
        .await?;

    Ok(inertia::render(
        "Destinations",
        props! {
            keyedIds => destinations.iter().filter(|d| d.passphrase().is_some()).map(|d| d.id).collect::<Vec<_>>(),
            destinations => destinations,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreDestination>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let name = form.name.as_str();
    let provider = form.provider.as_deref().unwrap_or("aws");
    let region = form.region.as_deref().unwrap_or("us-east-1");
    let encryption_enabled = form.encryption_enabled.unwrap_or_default();

    create!(Destination {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        name: name,
        provider: provider,
        bucket: &form.bucket,
        region: region,
        endpoint: form.endpoint.as_deref(),
        access_key: &form.access_key,
        secret_access_key: &form.secret_access_key,
        encryption_enabled: encryption_enabled,
        encryption_key: form.encryption_key.as_deref().filter(|_| encryption_enabled),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "destination.created",
        "infrastructure",
        "destination",
        Some(&form.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "S3 Storage Destination added successfully."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut destination: Destination,
    Valid(form): Valid<UpdateDestination>,
) -> laravel::Result<Redirect> {
    user.authorize(DestinationPolicy::update, &destination).await?;

    let name = form.name.present().cloned().unwrap_or_else(|| destination.name.clone());
    let provider = match form.provider.present() {
        Some(sent) => sent.clone().unwrap_or_else(|| "aws".to_string()),
        None => destination.provider.clone(),
    };
    let bucket = form
        .bucket
        .present()
        .cloned()
        .unwrap_or_else(|| destination.bucket.clone());
    let region = match form.region.present() {
        Some(sent) => sent.clone().unwrap_or_else(|| "us-east-1".to_string()),
        None => destination.region.clone(),
    };
    let endpoint = match form.endpoint.present() {
        Some(sent) => sent.clone(),
        None => destination.endpoint.clone(),
    };
    let access_key = form
        .access_key
        .present()
        .cloned()
        .unwrap_or_else(|| destination.access_key.clone());
    let secret_access_key = form
        .secret_access_key
        .clone()
        .unwrap_or_else(|| destination.secret_access_key.to_string());
    let encryption_enabled = form
        .encryption_enabled
        .present()
        .copied()
        .unwrap_or(destination.encryption_enabled);
    let stored_key = destination.passphrase().map(str::to_string);
    let sent_key = form.encryption_key.clone().filter(|key| !key.is_empty());
    let mut errors = InvalidInput::new();
    if stored_key.is_some() && sent_key.is_some() && stored_key != sent_key {
        errors.add(
            "encryption_key",
            "The encryption key cannot be changed: existing backups need it.",
        );
    }
    if encryption_enabled && stored_key.is_none() && sent_key.is_none() {
        errors.add("encryption_key", "An encryption key is required to encrypt backups.");
    }
    if !errors.is_empty() {
        return Err(errors.into());
    }
    let encryption_key = stored_key.or(sent_key.filter(|_| encryption_enabled));

    update!(destination {
        name: &name,
        provider: &provider,
        bucket: &bucket,
        region: &region,
        endpoint: endpoint.as_deref(),
        access_key: &access_key,
        secret_access_key: &secret_access_key,
        encryption_enabled: encryption_enabled,
        encryption_key: encryption_key.as_deref(),
        last_test_status: None::<String>,
        last_tested_at: None::<laravel::time::Timestamp>,
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "destination.updated",
        "infrastructure",
        "destination",
        Some(&destination.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "S3 Storage Destination updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, destination: Destination) -> laravel::Result<Redirect> {
    user.authorize(DestinationPolicy::delete, &destination).await?;
    let backups = ServiceBackup::query()
        .filter(ServiceBackup::destination_id.eq(Some(destination.id)))
        .count()
        .await?;
    if backups > 0 {
        let message = format!("Delete failed: {backups} backup(s) are stored in this destination.");
        return Ok(redirect!(index).with("status", message));
    }
    if PanelBackup::query()
        .filter(PanelBackup::destination_id.eq(destination.id))
        .exists()
        .await?
    {
        return Ok(redirect!(index).with(
            "status",
            "Delete failed: the panel backup is stored in this destination.",
        ));
    }
    let name = destination.name.clone();
    destination.delete().await?;

    AuditRecorded::emit(
        &user,
        "destination.deleted",
        "infrastructure",
        "destination",
        Some(&name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "S3 Storage Destination deleted."))
}

pub async fn test_raw(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<TestDestinationInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let secret_key = match form.secret_access_key.filter(|key| !key.is_empty()) {
        Some(sent) => sent,
        None => match form.id {
            Some(id) => Destination::query()
                .filter(Destination::id.eq(id) & crate::in_workspace!(Destination, scope))
                .first_or_fail()
                .await?
                .secret_access_key
                .to_string(),
            None => invalid!(secret_access_key => "The secret access key is required."),
        },
    };

    let outcome = s3::probe_bucket(&S3Destination {
        access_key: form.access_key,
        secret_key,
        bucket: form.bucket,
        region: form.region.unwrap_or_default(),
        endpoint: form.endpoint.unwrap_or_default(),
        provider: form.provider,
        passphrase: None,
    })
    .await;

    Ok(Json(bucket_test(outcome)))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut destination: Destination,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(DestinationPolicy::update, &destination).await?;

    let result = if destination.secret_access_key.is_empty() {
        ConnectionTest::failed("Stored secret key is empty. Edit the destination to re-save it.")
    } else {
        bucket_test(s3::probe_bucket(&destination.s3()).await)
    };
    update!(destination {
        last_test_status: Some(result.status()),
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    Ok(Json(result))
}

/// A reachable bucket has nothing to report beyond `ok`.
fn bucket_test(outcome: Result<(), String>) -> ConnectionTest {
    match outcome {
        Ok(()) => ConnectionTest {
            ok: true,
            message: None,
        },
        Err(message) => ConnectionTest::failed(message),
    }
}
