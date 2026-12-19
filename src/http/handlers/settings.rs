use laravel::auth::{Auth, Authenticated};
use laravel::http::Download;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::events::AuditRecorded;
use crate::http::dto::settings::{UpdatePassword, UpdateProfile};
use crate::models::{AuditLog, Project, Service, User, Workspace};

async fn recent_audit_logs(user: &User) -> laravel::Result<Vec<AuditLog>> {
    let scope = Workspace::active(user).await?.scope();
    AuditLog::query()
        .filter(crate::in_workspace!(AuditLog, scope))
        .order_by(AuditLog::id.desc())
        .limit(500)
        .get()
        .await
}

/// The services named in the audit log, newest first, so their icons can be shown.
async fn audited_services(user: &User, logs: &[AuditLog]) -> laravel::Result<Vec<Service>> {
    let scope = Workspace::active(user).await?.scope();
    let names: Vec<String> = logs
        .iter()
        .filter(|log| log.resource_type == "service")
        .filter_map(|log| log.resource_name.clone())
        .collect();

    Service::query()
        .filter(Service::project.exists_where(crate::in_workspace!(Project, scope)))
        .filter(Service::name.is_in(names))
        .order_by(Service::id.desc())
        .get()
        .await
}

async fn render_settings(user: &User, initial_tab: &str) -> laravel::Result<Page> {
    let audit_logs = recent_audit_logs(user).await?;
    let audit_services = audited_services(user, &audit_logs).await?;

    Ok(inertia::render(
        "Settings",
        props! {
            user => user,
            auditLogs => audit_logs,
            auditServices => audit_services,
            initialTab => initial_tab,
            panelOnSwarm => crate::actions::system_update::swarm_install(),
        },
    ))
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    render_settings(&user, "account").await
}

pub async fn audit_logs(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    render_settings(&user, "audit").await
}

pub async fn update_profile(
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<UpdateProfile>,
) -> laravel::Result<Redirect> {
    update!(user {
        name: &form.name,
        email: &form.email,
        avatar: form.avatar.as_deref(),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "account.profile_updated",
        "access",
        "user",
        Some(&form.name),
        Some(&format!("Updated profile email to {}", form.email)),
    )
    .await;

    Ok(Redirect::back().with("status", "Profile updated."))
}

pub async fn update_password(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    Valid(form): Valid<UpdatePassword>,
) -> laravel::Result<Redirect> {
    auth.update_password(&form.password).await?;

    AuditRecorded::emit(
        &user,
        "account.password_changed",
        "access",
        "user",
        Some(&user.email),
        Some("Password updated via Settings"),
    )
    .await;

    Ok(Redirect::back().with("status", "Password updated."))
}

pub async fn export_audit(Authenticated(user): Authenticated<User>) -> laravel::Result<Download> {
    let mut csv = csv::Writer::from_writer(Vec::new());
    csv.write_record([
        "id",
        "time",
        "actor",
        "category",
        "action",
        "resource_type",
        "resource_name",
        "metadata",
    ])?;

    for row in recent_audit_logs(&user).await? {
        csv.write_record([
            row.id.to_string(),
            row.created_at.to_string(),
            spreadsheet_safe(&row.user_email),
            spreadsheet_safe(&row.category),
            spreadsheet_safe(&row.action),
            spreadsheet_safe(&row.resource_type),
            spreadsheet_safe(row.resource_name.as_deref().unwrap_or("")),
            spreadsheet_safe(row.metadata.as_deref().unwrap_or("")),
        ])?;
    }

    Ok(Download::new("audit-logs.csv", csv.into_inner()?))
}

// Spreadsheets run cells starting with these as formulas...
fn spreadsheet_safe(cell: &str) -> String {
    if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{cell}")
    } else {
        cell.to_string()
    }
}
