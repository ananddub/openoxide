use app::jobs::DeployService;
use app::models::{AuditLog, Deployment, DeploymentStatus, Project, Server, Service, User};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;

#[laravel::test]
async fn only_an_earlier_successful_deployment_can_be_rolled_back_to(app: Application) -> laravel::Result<()> {
    let owner = user("rollback@example.com").await?;
    let other = user("other-rollback@example.com").await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.4",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "shop",
        slug: "shop",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
    })
    .await?;
    let earlier = succeeded(service.id).await?;
    let current = succeeded(service.id).await?;
    let queue = queue::fake();
    let url = |deployment: &Deployment| format!("/deployments/{}/rollbacks", deployment.id);

    app.post(url(&earlier)).acting_as(&other).await.assert_forbidden();
    app.post(url(&current))
        .header("accept", "application/json")
        .acting_as(&owner)
        .await
        .assert_status(409)
        .assert_json_path("code", "rollback_unavailable");
    queue.assert_pushed_times::<DeployService>(0);

    app.post(url(&earlier)).acting_as(&owner).await.assert_status(302);

    queue.assert_pushed_times::<DeployService>(1);
    let rollback = Deployment::query()
        .filter(Deployment::rollback_of_id.eq(Some(earlier.id)))
        .first()
        .await?
        .expect("rollback deployment");
    assert_eq!(rollback.status, DeploymentStatus::Queued);
    let logs = AuditLog::query().filter(AuditLog::user_id.eq(owner.id)).get().await?;
    assert!(logs.iter().any(|l| l.action == "deployment.rolled_back"));

    Ok(())
}

#[laravel::test]
async fn a_swarm_service_is_rolled_back_by_redeploying_an_earlier_release(app: Application) -> laravel::Result<()> {
    let owner = user("swarm-rollback@example.com").await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "manager",
        host: "10.0.0.5",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "shop",
        slug: "swarm-shop",
    })
    .await?;
    let mut service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
    })
    .await?;
    update!(service {
        deploy_mode: app::models::DeployMode::Swarm,
    })
    .await?;
    let earlier = succeeded(service.id).await?;
    succeeded(service.id).await?;
    let queue = queue::fake();

    app.post(format!("/deployments/{}/rollbacks", earlier.id))
        .acting_as(&owner)
        .await
        .assert_status(302);

    queue.assert_pushed_times::<DeployService>(1);
    let rollback = Deployment::query()
        .filter(Deployment::rollback_of_id.eq(Some(earlier.id)))
        .first()
        .await?
        .expect("rollback deployment");
    assert_eq!(rollback.service_id, service.id);

    Ok(())
}

async fn succeeded(service_id: u64) -> laravel::Result<Deployment> {
    create!(Deployment {
        service_id: service_id,
        status: DeploymentStatus::Succeeded,
        image_ref: Some("openoxide/web:1"),
        rollbackable: true,
    })
    .await
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Rollback User",
        email: email,
        password: "password123",
    })
    .await
}
