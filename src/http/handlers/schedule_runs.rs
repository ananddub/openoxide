use laravel::http::Json;
use laravel::prelude::*;

use crate::http::dto::pagination::{PageQuery, ResultList};
use crate::models::{Schedule, SchedulePolicy, ScheduleRunRecord, User};
use crate::services::log_files;

pub async fn index(
    Authenticated(user): Authenticated<User>,
    schedule: Schedule,
    Query(q): Query<PageQuery>,
) -> laravel::Result<Json<ResultList<serde_json::Value>>> {
    user.authorize(SchedulePolicy::view, &schedule).await?;

    let page = ScheduleRunRecord::query()
        .filter(ScheduleRunRecord::schedule_id.eq(schedule.id))
        .order_by(ScheduleRunRecord::id.desc())
        .cursor_paginate(q.page_size())
        .cursor(q.page_token.as_deref())
        .await?;
    let next_page_token = page.next_cursor().map(|cursor| cursor.to_string());
    let mut results = Vec::new();
    for run in page.into_items() {
        results.push(log_files::embed(&run, "output", run.log_path.as_deref()).await);
    }
    Ok(Json(ResultList {
        results,
        next_page_token,
    }))
}
