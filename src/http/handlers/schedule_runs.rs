use laravel::http::Json;
use laravel::prelude::*;

use crate::http::dto::pagination::{PageQuery, ResultList};
use crate::models::{Schedule, SchedulePolicy, ScheduleRunRecord, User};

pub async fn index(
    Authenticated(user): Authenticated<User>,
    schedule: Schedule,
    Query(q): Query<PageQuery>,
) -> laravel::Result<Json<ResultList<ScheduleRunRecord>>> {
    user.authorize(SchedulePolicy::view, &schedule).await?;

    let page = ScheduleRunRecord::query()
        .filter(ScheduleRunRecord::schedule_id.eq(schedule.id))
        .order_by(ScheduleRunRecord::id.desc())
        .cursor_paginate(q.page_size())
        .cursor(q.page_token.as_deref())
        .await?;
    Ok(Json(ResultList::from_page(page)))
}
