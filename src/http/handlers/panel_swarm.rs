use laravel::http::{Json, StatusCode};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::system_update::swarm_install;
use crate::http::dto::errors::ApiError;
use crate::models::{Server, User};
use crate::services::server_executor::ServerExecutor;
use crate::services::swarm;

/// The panel's own Swarm service, read from the local Host. Only a panel started by the Swarm stack has one.
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Value>> {
    if !user.is_panel_admin().await? {
        return Err(ApiError::response(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only the panel admin can see this.",
        ));
    }
    if !swarm_install() {
        return Ok(Json(json!({ "enabled": false })));
    }

    let local = Server::query()
        .filter(Server::is_local.eq(Some(true)))
        .order_by(Server::user_id.asc())
        .first()
        .await?;
    let Some(local) = local else {
        return Ok(Json(
            json!({ "enabled": true, "error": "The local Host is not set up, so the stack cannot be read." }),
        ));
    };
    let status = match ServerExecutor::new(&local).map(|executor| executor.docker(std::time::Duration::from_secs(20))) {
        Ok(docker) => swarm::panel_status(&docker).await,
        Err(error) => Err(error),
    };

    Ok(Json(match status {
        Ok(status) => json!({ "enabled": true, "status": status }),
        Err(error) => json!({ "enabled": true, "error": error }),
    }))
}
