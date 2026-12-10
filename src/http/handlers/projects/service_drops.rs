use laravel::auth::Authenticated;
use laravel::model::update;
use laravel::prelude::*;
use laravel::storage;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::services::SaveServiceDrop;
use crate::http::handlers::projects::services;
use crate::models::{Service, ServiceKind, ServicePolicy, User};
use crate::services::deploy::archive::{self, forget};

const EXTENSIONS: [&str; 4] = [".zip", ".tar", ".tar.gz", ".tgz"];

/// Keeps the uploaded archive, and the build path inside it, for the service's next deployment.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    service: Service,
    Valid(form): Valid<SaveServiceDrop>,
) -> laravel::Result<Redirect> {
    let service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;
    if service.kind != ServiceKind::App {
        invalid!(archive => "Only applications can be deployed from an archive.");
    }

    // Sent empty, the build path goes back to the archive root.
    let build_path = match form.drop_build_path.as_deref() {
        Some(path) => match archive::build_path(path) {
            Ok(path) => Some(path).filter(|path| !path.is_empty()),
            Err(error) => invalid!(drop_build_path => error),
        },
        None => None,
    };
    if form.archive.is_none() && service.drop_archive_path.is_none() {
        invalid!(archive => "Choose a .zip, .tar or .tar.gz archive to upload.");
    }

    let mut kept = None;
    if let Some(upload) = &form.archive {
        let name = upload.client_name().to_ascii_lowercase();
        if !EXTENSIONS.iter().any(|extension| name.ends_with(extension)) {
            invalid!(archive => "Upload a .zip, .tar, .tar.gz or .tgz archive.");
        }
        let bytes = upload.bytes().await?;
        let inspected = match archive::inspect(&bytes) {
            Ok(inspected) => inspected,
            Err(error) => invalid!(archive => error),
        };
        // Named for what it is rather than what the browser called it, so it is never mistaken
        // for another kind when unpacked.
        let path = format!(
            "drops/{}/{}.{}",
            service.id,
            laravel::str::random(32),
            inspected.kind.extension()
        );
        storage::put(&path, bytes).await?;
        kept = Some((path, upload.client_name().to_string(), upload.size(), inspected));
    }

    let previous = service.drop_archive_path.clone();
    let mut service = service;
    update!(service {
        source_type: Some("DROP"),
        drop_build_path: build_path,
    })
    .await?;
    if let Some((path, name, size, inspected)) = kept {
        update!(service {
            drop_archive_path: Some(path),
            drop_archive_name: Some(name),
            drop_archive_size: Some(size as i64),
            drop_archive_root: inspected.root,
            detected_framework: inspected.framework.map(str::to_string),
        })
        .await?;
        if let Some(previous) = previous {
            forget(&previous).await;
        }
    }

    AuditRecorded::emit(
        &user,
        "service.drop_saved",
        "deployments",
        "service",
        Some(&service.name),
        None,
    )
    .await;

    Ok(redirect!(services::show, &service).with("status", "Archive saved. Deploy to publish it."))
}

/// Removes the stored archive; the service keeps its other settings.
pub async fn destroy(Authenticated(user): Authenticated<User>, service: Service) -> laravel::Result<Redirect> {
    let mut service = Service::query().with(Service::project).find_or_fail(service.id).await?;
    user.authorize(ServicePolicy::update, &service).await?;

    if let Some(path) = service.drop_archive_path.clone() {
        update!(service {
            drop_archive_path: None::<String>,
            drop_archive_name: None::<String>,
            drop_archive_size: None::<i64>,
            drop_archive_root: None::<String>,
            detected_framework: None::<String>,
        })
        .await?;
        forget(&path).await;
    }

    Ok(redirect!(services::show, &service).with("status", "Archive removed."))
}
