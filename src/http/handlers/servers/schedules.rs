use laravel::auth::Authenticated;
use laravel::prelude::*;

use crate::actions;
use crate::http::dto::schedules::SaveSchedule;
use crate::models::{ScheduleScope, Server, ServerPolicy, User};

pub async fn store(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Valid(form): Valid<SaveSchedule>,
) -> laravel::Result<Redirect> {
    user.authorize(ServerPolicy::update, &server).await?;
    actions::schedules::create_script(&user, ScheduleScope::Server, &server, &form).await?;

    Ok(Redirect::back().with("status", "Schedule created."))
}
