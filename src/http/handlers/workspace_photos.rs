use laravel::model::update;
use laravel::prelude::*;
use laravel::storage::{self, FileResponse};

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::workspaces::SaveWorkspacePhoto;
use crate::http::handlers::workspaces::managed;
use crate::models::User;

const DIRECTORY: &str = "workspace-photos";

/// Every member sees the photo, so it is served through the application rather than from a public path.
pub async fn show(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<FileResponse> {
    let (workspace, _) = managed(&user, id).await?;
    let path = workspace.photo_path.ok_or_else(ApiError::not_found)?;

    storage::response(&path)
}

/// Replaces the photo. Only an admin or owner may change it.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(form): Valid<SaveWorkspacePhoto>,
) -> laravel::Result<Redirect> {
    let (mut workspace, role) = managed(&user, id).await?;
    if !role.can_manage() {
        return Err(laravel::abort(403));
    }

    let path = form.photo.store(DIRECTORY).await?;
    let previous = workspace.photo_path.clone();
    update!(workspace { photo_path: Some(path) }).await?;
    forget(previous).await;

    AuditRecorded::emit(
        &user,
        "workspace.photo_updated",
        "access",
        "workspace",
        Some(&workspace.name),
        None,
    )
    .await;

    Ok(Redirect::back().with("status", "Workspace photo updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Redirect> {
    let (mut workspace, role) = managed(&user, id).await?;
    if !role.can_manage() {
        return Err(laravel::abort(403));
    }

    let previous = workspace.photo_path.clone();
    update!(workspace {
        photo_path: None::<String>
    })
    .await?;
    forget(previous).await;

    AuditRecorded::emit(
        &user,
        "workspace.photo_removed",
        "access",
        "workspace",
        Some(&workspace.name),
        None,
    )
    .await;

    Ok(Redirect::back().with("status", "Workspace photo removed."))
}

/// A leftover file is only wasted space, so a failure is logged and not returned.
async fn forget(path: Option<String>) {
    let Some(path) = path else { return };
    if let Err(error) = storage::delete(&path).await {
        tracing::warn!(%path, %error, "could not remove a workspace photo");
    }
}
