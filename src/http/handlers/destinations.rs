use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::events::AuditRecorded;
use crate::http::dto::connection_test::ConnectionTest;
use crate::http::dto::destinations::{StoreDestination, TestDestinationInput, UpdateDestination};
use crate::models::{Destination, DestinationPolicy, ServiceBackup, User};
use crate::services::s3;

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let destinations = Destination::query()
        .filter(Destination::user_id.eq(user.id))
        .order_by(Destination::id.desc())
        .get()
        .await?;

    Ok(inertia::render(
        "Destinations",
        props! {
            destinations => destinations,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreDestination>,
) -> laravel::Result<Redirect> {
    let name = form.name.as_str();
    let provider = form.provider.as_deref().unwrap_or("aws");
    let region = form.region.as_deref().unwrap_or("us-east-1");

    create!(Destination {
        user_id: user.id,
        name: name,
        provider: provider,
        bucket: &form.bucket,
        region: region,
        endpoint: form.endpoint.as_deref(),
        access_key: &form.access_key,
        secret_access_key: &form.secret_access_key,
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

    update!(destination {
        name: &name,
        provider: &provider,
        bucket: &bucket,
        region: &region,
        endpoint: endpoint.as_deref(),
        access_key: &access_key,
        secret_access_key: &secret_access_key,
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
    Authenticated(_user): Authenticated<User>,
    Valid(form): Valid<TestDestinationInput>,
) -> laravel::Result<Json<ConnectionTest>> {
    let provider = form.provider.as_deref().unwrap_or("aws");
    let region = form.region.as_deref().unwrap_or("us-east-1");

    let outcome = s3::probe_bucket(
        provider,
        &form.bucket,
        region,
        form.endpoint.as_deref(),
        &form.access_key,
        &form.secret_access_key,
    )
    .await;

    Ok(Json(bucket_test(outcome)))
}

pub async fn test_saved(
    Authenticated(user): Authenticated<User>,
    mut destination: Destination,
) -> laravel::Result<Json<ConnectionTest>> {
    user.authorize(DestinationPolicy::update, &destination).await?;

    let secret_key = destination.secret_access_key.to_string();
    let result = if secret_key.is_empty() {
        ConnectionTest::failed("Stored secret key is empty. Edit the destination to re-save it.")
    } else {
        bucket_test(
            s3::probe_bucket(
                &destination.provider,
                &destination.bucket,
                &destination.region,
                destination.endpoint.as_deref(),
                &destination.access_key,
                &secret_key,
            )
            .await,
        )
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
