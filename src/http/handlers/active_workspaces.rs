use laravel::prelude::*;

use crate::http::dto::errors::ApiError;
use crate::http::dto::workspaces::SwitchWorkspace;
use crate::http::handlers::projects;
use crate::models::{User, Workspace};

/// Switches the workspace the user works in; every page then shows that workspace's data.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SwitchWorkspace>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::find(form.workspace_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    workspace.role_of(user.id).await?.ok_or_else(ApiError::not_found)?;
    workspace.switch_to(&user).await?;

    Ok(redirect!(projects::index))
}
