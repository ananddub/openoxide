//! A shell is only offered for a container the host could confirm; a host that cannot answer is a clean 502.

use app::models::{Project, Server, Service, User};
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn a_standalone_terminal_on_an_unreachable_host_is_a_clean_bad_gateway(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Owner",
        email: "terminal-down@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "core",
        slug: "core",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "down-node",
        host: "10.0.0.13",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "single",
    })
    .await?;

    let response = app
        .post(format!("/services/{}/terminal", service.id))
        .acting_as(&user)
        .json(serde_json::json!({}))
        .await;

    response.assert_status(StatusCode::BAD_GATEWAY);
    assert_eq!(response.json()["code"], "remote_failed");
    Ok(())
}
