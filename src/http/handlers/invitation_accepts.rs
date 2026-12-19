use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::http::dto::errors::ApiError;
use crate::http::handlers::projects;
use crate::models::{User, Workspace, WorkspaceInvitation};

/// Shows who invited the signed-in user, so they can confirm before joining.
pub async fn show(Authenticated(user): Authenticated<User>, Params(token): Params<String>) -> laravel::Result<Page> {
    let invitation = open_for(&user, &token).await?;
    let workspace = Workspace::find(invitation.workspace_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let inviter = User::find(invitation.invited_by).await?.map(|inviter| inviter.name);

    Ok(inertia::render(
        "AcceptInvitation",
        props! {
            token => token,
            workspaceName => workspace.name,
            role => invitation.role,
            inviter => inviter,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Params(token): Params<String>,
) -> laravel::Result<Redirect> {
    let invitation = open_for(&user, &token).await?;
    invitation.accept(&user).await?;

    Ok(redirect!(projects::index).with("status", "You joined the workspace."))
}

/// A pending, unexpired invitation addressed to this user's email; anyone else gets a 404, so a
/// guessed link reveals nothing.
async fn open_for(user: &User, token: &str) -> laravel::Result<WorkspaceInvitation> {
    WorkspaceInvitation::query()
        .filter(WorkspaceInvitation::token.eq(token))
        .first()
        .await?
        .filter(|invitation| invitation.is_open() && invitation.email.eq_ignore_ascii_case(&user.email))
        .ok_or_else(ApiError::not_found)
}
