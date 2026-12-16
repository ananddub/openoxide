use app::models::{AuditLog, Deployment, DeploymentStatus, Project, Service, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn deleting_a_finished_deployment_removes_it_and_is_audited(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let deployment = deployment_for(&owner, DeploymentStatus::Succeeded).await?;

    app.delete(format!("/deployments/{}", deployment.id))
        .acting_as(&owner)
        .await
        .assert_redirect();

    assert!(Deployment::find(deployment.id).await?.is_none());
    assert!(
        AuditLog::query()
            .get()
            .await?
            .iter()
            .any(|log| log.action == "deployment.deleted")
    );

    Ok(())
}

#[laravel::test]
async fn an_active_deployment_must_be_cancelled_before_deleting(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let deployment = deployment_for(&owner, DeploymentStatus::Running).await?;
    let url = format!("/deployments/{}", deployment.id);

    app.delete(&url)
        .acting_as(&owner)
        .header("accept", "application/json")
        .await
        .assert_status(409)
        .assert_json_path("code", "deployment_active");
    assert!(Deployment::find(deployment.id).await?.is_some());

    app.delete(format!("{url}?force=true"))
        .acting_as(&owner)
        .await
        .assert_redirect();
    assert!(Deployment::find(deployment.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn another_users_deployment_cannot_be_deleted(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let intruder = user("intruder@example.com").await?;
    let deployment = deployment_for(&owner, DeploymentStatus::Failed).await?;

    app.delete(format!("/deployments/{}", deployment.id))
        .acting_as(&intruder)
        .await
        .assert_forbidden();
    app.delete("/deployments")
        .acting_as(&intruder)
        .json(json!({ "ids": [deployment.id] }))
        .await
        .assert_not_found();
    assert!(Deployment::find(deployment.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn bulk_delete_removes_finished_and_keeps_active_unless_forced(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let other = user("other@example.com").await?;
    let done = deployment_for(&owner, DeploymentStatus::Succeeded).await?;
    let failed = create!(Deployment {
        service_id: done.service_id,
        status: DeploymentStatus::Failed,
    })
    .await?;
    let queued = create!(Deployment {
        service_id: done.service_id,
        status: DeploymentStatus::Queued,
    })
    .await?;
    let foreign = deployment_for(&other, DeploymentStatus::Succeeded).await?;
    let ids = json!({ "ids": [done.id, failed.id, queued.id, foreign.id] });

    app.delete("/deployments")
        .acting_as(&owner)
        .json(ids.clone())
        .await
        .assert_redirect();
    assert!(Deployment::find(done.id).await?.is_none());
    assert!(Deployment::find(failed.id).await?.is_none());
    assert!(Deployment::find(queued.id).await?.is_some());
    assert!(Deployment::find(foreign.id).await?.is_some());

    app.delete("/deployments?force=true")
        .acting_as(&owner)
        .json(ids.clone())
        .await
        .assert_redirect();
    assert!(Deployment::find(queued.id).await?.is_none());
    assert!(Deployment::find(foreign.id).await?.is_some());

    Ok(())
}

#[laravel::test]
async fn bulk_delete_requires_ids_and_a_session(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;

    app.delete("/deployments")
        .acting_as(&owner)
        .json(json!({ "ids": [] }))
        .header("accept", "application/json")
        .await
        .assert_status(422);
    app.delete("/deployments")
        .json(json!({ "ids": [1] }))
        .await
        .assert_unauthorized();

    Ok(())
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Deployer",
        email: email,
        password: "password123",
    })
    .await
}

async fn deployment_for(user: &User, status: DeploymentStatus) -> laravel::Result<Deployment> {
    let project = create!(Project {
        user_id: user.id,
        name: "p",
        slug: format!("p-{}", user.id),
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
    })
    .await?;
    create!(Deployment {
        service_id: service.id,
        status: status,
    })
    .await
}
