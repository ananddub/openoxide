use laravel::auth::Authenticated;
use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::events::AuditRecorded;
use crate::http::dto::infra::StoreTraefikDirectoryInput;
use crate::models::{Server, ServerPolicy, User};
use crate::services::proxy;

pub async fn store(
    Authenticated(user): Authenticated<User>,
    server: Server,
    Valid(input): Valid<StoreTraefikDirectoryInput>,
) -> laravel::Result<(StatusCode, Json<Value>)> {
    user.authorize(ServerPolicy::update, &server).await?;

    match proxy::create_directory(&server, &input.path).await {
        Ok(path) => {
            AuditRecorded::emit(
                &user,
                "infra.traefik_directory_created",
                "infrastructure",
                "server",
                Some(&server.name),
                None,
            )
            .await;
            Ok((StatusCode::CREATED, Json(json!({ "ok": true, "path": path }))))
        }
        Err(error) => Err(super::failed(error)),
    }
}
