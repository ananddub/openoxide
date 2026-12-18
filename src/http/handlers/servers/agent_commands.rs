pub mod output;

use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::model::create;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::events::AuditRecorded;
use crate::http::dto::errors::ApiError;
use crate::http::dto::pagination::{PageQuery, ResultList};
use crate::http::dto::servers::RunAgentCommand;
use crate::models::{AgentCommand, Server, ServerPolicy, User};
use crate::services::{agent, log_files};

pub async fn index(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Query(q): Query<PageQuery>,
) -> laravel::Result<Json<ResultList<Value>>> {
    user.authorize(ServerPolicy::view, &server).await?;

    let page = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(server.id))
        .order_by(AgentCommand::id.desc())
        .cursor_paginate(q.page_size())
        .cursor(q.page_token.as_deref())
        .await?;
    let next_page_token = page.next_cursor().map(|cursor| cursor.to_string());
    let mut results = Vec::new();
    for command in page.into_items() {
        results.push(log_files::embed(&command, "output", command.log_path.as_deref()).await);
    }
    Ok(Json(ResultList {
        results,
        next_page_token,
    }))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Valid(form): Valid<RunAgentCommand>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::update, &server).await?;

    if !agent::is_live(&server) {
        return Err(ApiError::response(
            StatusCode::CONFLICT,
            "agent_not_connected",
            "The agent is not connected.",
        ));
    }

    let kind = match form.into_kind() {
        Ok(kind) => kind,
        Err(error) => {
            return Err(ApiError::response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_command",
                error,
            ));
        }
    };
    let name = kind.name();
    let payload = serde_json::to_string(&kind)?;

    let command = create!(AgentCommand {
        server_id: server.id,
        requested_by: Some(user.id),
        kind: name,
        payload: payload.as_str(),
    })
    .await?;

    AuditRecorded::emit(
        &user,
        "server.command",
        "infrastructure",
        "server",
        Some(&server.name),
        Some(name),
    )
    .await;

    Ok((StatusCode::CREATED, Json(json!({ "id": command.id }))))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    command: AgentCommand,
) -> laravel::Result<Json<AgentCommand>> {
    let server = Server::query().find_or_fail(command.server_id).await?;
    user.authorize(ServerPolicy::view, &server).await?;

    Ok(Json(command))
}
