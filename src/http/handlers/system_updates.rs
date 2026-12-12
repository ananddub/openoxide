use laravel::http::{IntoResponse, Response, header};
use laravel::prelude::*;
use serde::Serialize;

use crate::actions::system_update;
use crate::models::User;
use crate::services::update::release::{self, Latest};
use crate::services::update::{self, Run, current_version};

#[derive(Serialize)]
pub struct State {
    pub current: String,
    pub latest: Option<String>,
    pub update_available: bool,
    pub notes: Option<String>,
    pub checked_at: Option<i64>,
    pub check_error: Option<String>,
    pub can_update: bool,
    pub blocked_reason: Option<String>,
    pub run: Option<Run>,
}

/// Everyone sees the versions; only the panel admin sees checks, blockers and run details.
pub async fn state(user: &User, latest: Latest) -> laravel::Result<State> {
    let current = current_version();
    let admin = user.is_panel_admin().await?;
    let manifest = latest.manifest.as_ref();
    let update_available = manifest.is_some_and(|m| release::is_newer(&m.version, &current));
    let blocked_reason = system_update::unsupported_reason().or_else(|| {
        manifest
            .and_then(|m| release::incompatibility(m, &current))
            .filter(|_| update_available)
    });

    Ok(State {
        latest: manifest.map(|m| m.version.clone()),
        update_available,
        notes: manifest.map(|m| m.notes.clone()),
        checked_at: (latest.checked_at > 0).then_some(latest.checked_at),
        check_error: latest.error.filter(|_| admin),
        can_update: admin && update_available && blocked_reason.is_none(),
        blocked_reason: blocked_reason.filter(|_| admin),
        run: update::store().current().filter(|_| admin),
        current,
    })
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let state = state(&user, release::cached().await).await?;
    Ok(Json(state).with_header(header::CACHE_CONTROL, "no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StartUpdate {
    #[validate(required, max_length(40))]
    pub version: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<StartUpdate>,
) -> laravel::Result<Response> {
    if !user.is_panel_admin().await? {
        return Err(laravel::abort(403));
    }
    let run = system_update::start(&user, &input.version).await?;
    Ok(Json(run).with_status(StatusCode::ACCEPTED))
}
