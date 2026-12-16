use app::jobs::DeployService;
use app::models::{Project, Server, Service, ServiceStatus, User};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test]
async fn bulk_deploy_queues_owned_services_and_skips_the_rest(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let other = user("other@example.com").await?;
    let queue = queue::fake();
    let placed = service_for(&owner, "api", true).await?;
    let unplaced = service_for(&owner, "worker", false).await?;
    let foreign = service_for(&other, "theirs", true).await?;

    app.post("/service-bulk-actions")
        .acting_as(&owner)
        .json(json!({ "action": "deploy", "ids": [placed.id, unplaced.id, foreign.id] }))
        .await
        .assert_redirect();

    queue.assert_pushed_times::<DeployService>(1);

    Ok(())
}

#[laravel::test]
async fn bulk_actions_reject_unknown_actions_and_other_users(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let intruder = user("intruder@example.com").await?;
    let service = service_for(&owner, "api", true).await?;

    app.post("/service-bulk-actions")
        .acting_as(&owner)
        .json(json!({ "action": "explode", "ids": [service.id] }))
        .header("accept", "application/json")
        .await
        .assert_status(422);
    app.post("/service-bulk-actions")
        .acting_as(&owner)
        .json(json!({ "action": "stop", "ids": [] }))
        .header("accept", "application/json")
        .await
        .assert_status(422);
    app.post("/service-bulk-actions")
        .acting_as(&intruder)
        .json(json!({ "action": "stop", "ids": [service.id] }))
        .await
        .assert_not_found();
    app.post("/service-bulk-actions")
        .json(json!({ "action": "stop", "ids": [service.id] }))
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test]
async fn bulk_stop_skips_services_without_a_reachable_host(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let unplaced = service_for(&owner, "worker", false).await?;

    app.post("/service-bulk-actions")
        .acting_as(&owner)
        .json(json!({ "action": "stop", "ids": [unplaced.id] }))
        .await
        .assert_redirect();

    assert_eq!(Service::find(unplaced.id).await?.unwrap().status, ServiceStatus::Idle);

    Ok(())
}

#[laravel::test]
async fn bulk_delete_removes_only_owned_services(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let other = user("other@example.com").await?;
    let first = service_for(&owner, "api", false).await?;
    let second = service_for(&owner, "worker", false).await?;
    let foreign = service_for(&other, "theirs", false).await?;

    app.delete("/service-bulk-actions")
        .acting_as(&owner)
        .json(json!({ "ids": [first.id, second.id, foreign.id] }))
        .await
        .assert_redirect();

    assert!(Service::find(first.id).await?.is_none());
    assert!(Service::find(second.id).await?.is_none());
    assert!(Service::find(foreign.id).await?.is_some());

    app.delete("/service-bulk-actions")
        .acting_as(&owner)
        .json(json!({ "ids": [foreign.id] }))
        .await
        .assert_not_found();
    app.delete("/service-bulk-actions")
        .json(json!({ "ids": [foreign.id] }))
        .await
        .assert_unauthorized();

    Ok(())
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Owner",
        email: email,
        password: "password123",
    })
    .await
}

async fn service_for(user: &User, name: &str, placed: bool) -> laravel::Result<Service> {
    let project = match Project::query().filter(Project::user_id.eq(user.id)).first().await? {
        Some(project) => project,
        None => {
            create!(Project {
                user_id: user.id,
                name: "p",
                slug: format!("p-{}", user.id),
            })
            .await?
        }
    };
    let server_id = if placed {
        Some(
            create!(Server {
                user_id: user.id,
                name: format!("node-{name}"),
                host: "10.0.0.9",
            })
            .await?
            .id,
        )
    } else {
        None
    };
    create!(Service {
        project_id: project.id,
        server_id: server_id,
        name: name,
    })
    .await
}
