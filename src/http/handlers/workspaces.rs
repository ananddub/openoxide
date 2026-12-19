use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde::Serialize;

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::workspaces::SaveWorkspace;
use crate::models::{InvitationStatus, User, Workspace, WorkspaceInvitation, WorkspaceMember, WorkspaceRole};

#[derive(Serialize)]
struct MemberView {
    id: u64,
    user_id: u64,
    name: String,
    email: String,
    role: WorkspaceRole,
}

#[derive(Serialize)]
struct InvitationView {
    id: u64,
    email: String,
    role: WorkspaceRole,
    token: String,
    expires_at: laravel::time::Timestamp,
}

/// What the settings sheet and page show: the active workspace's members and its open invitations.
#[derive(Serialize)]
pub struct WorkspaceSettings {
    members: Vec<MemberView>,
    invitations: Vec<InvitationView>,
}

impl WorkspaceSettings {
    pub async fn load(user: &User) -> laravel::Result<Self> {
        let active = Workspace::active(user).await?;
        let members = WorkspaceMember::query()
            .filter(WorkspaceMember::workspace_id.eq(active.id()))
            .with(WorkspaceMember::user)
            .order_by(WorkspaceMember::id.asc())
            .get()
            .await?
            .into_iter()
            .filter_map(|member| {
                let person = member.user.try_loaded()?;
                Some(MemberView {
                    id: member.id,
                    user_id: person.id,
                    name: person.name.clone(),
                    email: person.email.clone(),
                    role: member.role,
                })
            })
            .collect();

        let invitations = if active.role.can_manage() {
            WorkspaceInvitation::query()
                .filter(
                    WorkspaceInvitation::workspace_id.eq(active.id())
                        & WorkspaceInvitation::status.eq(InvitationStatus::Pending),
                )
                .order_by(WorkspaceInvitation::id.desc())
                .get()
                .await?
                .into_iter()
                .filter(WorkspaceInvitation::is_open)
                .map(|invitation| InvitationView {
                    id: invitation.id,
                    email: invitation.email,
                    role: invitation.role,
                    token: invitation.token,
                    expires_at: invitation.expires_at,
                })
                .collect()
        } else {
            Vec::new()
        };

        Ok(Self { members, invitations })
    }
}

/// The active workspace's settings, for someone who opens the page directly.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let settings = WorkspaceSettings::load(&user).await?;

    Ok(inertia::render("Workspace", props! { workspaceSettings => settings }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<SaveWorkspace>,
) -> laravel::Result<Redirect> {
    let workspace = Workspace::open(&user, form.name.trim(), false).await?;
    workspace.switch_to(&user).await?;

    AuditRecorded::emit(
        &user,
        "workspace.created",
        "access",
        "workspace",
        Some(&workspace.name),
        None,
    )
    .await;

    Ok(redirect!(index).with("status", "Workspace created."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<u64>,
    Valid(form): Valid<SaveWorkspace>,
) -> laravel::Result<Redirect> {
    let (mut workspace, role) = managed(&user, id).await?;
    if !role.can_manage() {
        return Err(laravel::abort(403));
    }
    let name = form.name.trim();
    update!(workspace { name: name }).await?;

    AuditRecorded::emit(&user, "workspace.updated", "access", "workspace", Some(name), None).await;

    Ok(Redirect::back().with("status", "Workspace updated."))
}

/// Only the owner may delete a workspace, never a personal one, and only once it holds no
/// servers or projects, so deleting never takes anyone's infrastructure with it.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<u64>) -> laravel::Result<Redirect> {
    let (workspace, role) = managed(&user, id).await?;
    if role != WorkspaceRole::Owner {
        return Err(laravel::abort(403));
    }
    if workspace.is_personal {
        invalid!(name => "A personal workspace cannot be deleted.");
    }
    if !workspace.is_empty().await? {
        invalid!(name => "Move or delete this workspace's servers and projects first.");
    }

    let name = workspace.name.clone();
    update!(User::query().filter(User::active_workspace_id.eq(workspace.id)) {
        active_workspace_id: None::<u64>,
    })
    .await?;
    workspace.delete().await?;

    AuditRecorded::emit(&user, "workspace.deleted", "access", "workspace", Some(&name), None).await;

    Ok(redirect!(index).with("status", "Workspace deleted."))
}

pub(super) async fn managed(user: &User, id: u64) -> laravel::Result<(Workspace, WorkspaceRole)> {
    let workspace = Workspace::find(id).await?.ok_or_else(ApiError::not_found)?;
    let role = workspace.role_of(user.id).await?.ok_or_else(ApiError::not_found)?;

    Ok((workspace, role))
}
