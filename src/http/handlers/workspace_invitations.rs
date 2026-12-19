use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::workspaces::InviteMember;
use crate::models::{InvitationStatus, User, Workspace, WorkspaceInvitation, WorkspaceRole};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<InviteMember>,
) -> laravel::Result<Redirect> {
    let active = Workspace::active(&user).await?;
    active.authorize_management()?;
    if form.role == WorkspaceRole::Owner {
        invalid!(role => "Invite the person as an admin or a member.");
    }
    if form.role == WorkspaceRole::Admin && active.role != WorkspaceRole::Owner {
        return Err(laravel::abort(403));
    }

    let already_member = User::query()
        .filter(User::email.eq(&form.email))
        .first()
        .await?
        .map(|invitee| invitee.id);
    if let Some(invitee_id) = already_member
        && active.workspace.role_of(invitee_id).await?.is_some()
    {
        invalid!(email => "This person is already a member.");
    }

    WorkspaceInvitation::issue(&active.workspace, &user, &form.email, form.role).await?;

    AuditRecorded::emit(
        &user,
        "workspace.member_invited",
        "access",
        "workspace",
        Some(&form.email),
        None,
    )
    .await;

    Ok(Redirect::back().with("status", "Invitation created. Share its link with the person."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Redirect> {
    let active = Workspace::active(&user).await?;
    active.authorize_management()?;
    let mut invitation = WorkspaceInvitation::query()
        .filter(WorkspaceInvitation::id.eq(id) & WorkspaceInvitation::workspace_id.eq(active.id()))
        .first()
        .await?
        .ok_or_else(ApiError::not_found)?;
    update!(invitation {
        status: InvitationStatus::Revoked,
    })
    .await?;

    Ok(Redirect::back().with("status", "Invitation revoked."))
}
