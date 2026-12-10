use std::time::Duration;

use laravel::auth::Authenticated;
use laravel::http::Json;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use serde_json::json;

use crate::models::{AgentCommand, Server, ServerPolicy, User};

const POLL: Duration = Duration::from_millis(400);
const MAX_STREAM: Duration = Duration::from_secs(900);

/// Streams a command's output as it is written to the mailbox row by the agent session.
pub async fn show(Authenticated(user): Authenticated<User>, command: AgentCommand) -> laravel::Result<EventStream> {
    let server = Server::query().find_or_fail(command.server_id).await?;
    user.authorize(ServerPolicy::view, &server).await?;

    Ok(EventStream::channel(async move |sender| {
        let deadline = tokio::time::Instant::now() + MAX_STREAM;
        let mut sent = 0usize;

        loop {
            let current = AgentCommand::query().find_or_fail(command.id).await?;
            let output = current.output.clone().unwrap_or_default();

            if output.len() < sent {
                sent = 0;
            }
            if output.len() > sent {
                let text = output[sent..].to_string();
                sent = output.len();
                if sender
                    .send(Event::new("output", Json(json!({ "text": text }))))
                    .await
                    .is_err()
                {
                    return Ok(());
                }
            }

            if current.status.is_finished() {
                sender
                    .send(Event::new(
                        "done",
                        Json(json!({ "status": current.status, "exit_code": current.exit_code })),
                    ))
                    .await?;
                return Ok(());
            }
            if tokio::time::Instant::now() >= deadline {
                return Ok(());
            }
            tokio::time::sleep(POLL).await;
        }
    }))
}
