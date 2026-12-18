use app::jobs::DeployService;
use app::models::{AuditLog, Deployment, DeploymentStatus, Project, Server, Service, User};
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_api_reports_laravels_version(app: Application) {
    app.get("/api/version")
        .await
        .assert_ok()
        .assert_json(json!({ "laravel": laravel::VERSION }));
}

#[laravel::test]
async fn api_failures_share_one_shape(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let deployment = deployment_for(&owner).await?;

    app.get("/api/v1/nope")
        .await
        .assert_not_found()
        .assert_json_path("code", "not_found");
    app.post(format!("/api/v1/services/{}/deployments", deployment.service_id))
        .acting_as(&owner)
        .json(json!({ "request_id": "x".repeat(65) }))
        .await
        .assert_invalid(&["request_id"])
        .assert_json_path("code", "invalid_input");

    Ok(())
}

#[laravel::test]
async fn users_only_see_their_own_deployments(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let other = user("other@example.com").await?;
    let mine = deployment_for(&owner).await?;
    deployment_for(&other).await?;

    app.get("/api/v1/deployments")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_count_at("results", 1)
        .assert_json_path("results.0.id", mine.id)
        .assert_json_missing_path("results.0.logs");

    app.get("/deployments")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("deployments.0.id", mine.id)
        .has_count("deployments", 1);

    Ok(())
}

#[laravel::test]
async fn deployment_history_filters_by_status_and_type(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let older = deployment_for(&owner).await?;
    let failed = create!(Deployment {
        service_id: older.service_id,
        status: DeploymentStatus::Failed,
    })
    .await?;

    app.get("/deployments?status=failed")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("deployments", 1)
        .equals("deployments.0.id", failed.id);

    app.get("/deployments?kind=database")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .has_count("deployments", 0);

    Ok(())
}

#[laravel::test]
async fn deployments_are_paged_and_filtered(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let older = deployment_for(&owner).await?;
    let newer = create!(Deployment {
        service_id: older.service_id,
        status: DeploymentStatus::Failed,
    })
    .await?;
    let log_path = LogKind::Deployment.path(newer.id);
    log_files::write(&log_path, "git clone failed: denied").await?;
    update!(Deployment::query().filter(Deployment::id.eq(newer.id)) { log_path: Some(log_path.as_str()) }).await?;

    let first = app.get("/api/v1/deployments?max_page_size=1").acting_as(&owner).await;
    first.assert_ok().assert_json_path("results.0.id", newer.id);
    let token = first.json()["next_page_token"]
        .as_str()
        .expect("a second page")
        .to_string();
    app.get(format!("/api/v1/deployments?max_page_size=1&page_token={token}"))
        .acting_as(&owner)
        .await
        .assert_json_path("results.0.id", older.id)
        .assert_json_path("next_page_token", serde_json::Value::Null);

    app.get(format!(
        "/api/v1/deployments?status=failed&service_id={}",
        older.service_id
    ))
    .acting_as(&owner)
    .await
    .assert_json_count_at("results", 1)
    .assert_json_path("results.0.id", newer.id);

    app.get(format!("/api/v1/deployments/{}", newer.id))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("error.code", "deployment_failed")
        .assert_json_path("error.message", "git clone failed: denied");

    Ok(())
}

#[laravel::test]
async fn other_users_resources_look_missing(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let other = user("other@example.com").await?;
    let theirs = deployment_for(&other).await?;
    let queue = queue::fake();

    for url in [
        format!("/api/v1/deployments/{}", theirs.id),
        "/api/v1/deployments/999999".to_string(),
    ] {
        app.get(url)
            .acting_as(&owner)
            .await
            .assert_not_found()
            .assert_json_path("code", "not_found");
    }
    app.post(format!("/api/v1/services/{}/deploy", theirs.service_id))
        .acting_as(&owner)
        .await
        .assert_not_found();
    queue.assert_nothing_pushed();

    Ok(())
}

#[laravel::test]
async fn deploys_are_deduplicated(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let mut existing = deployment_for(&owner).await?;
    update!(existing {
        status: DeploymentStatus::Succeeded,
    })
    .await?;
    let server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.5",
    })
    .await?;
    update!(Service::query().filter(Service::id.eq(existing.service_id)) {
        server_id: Some(server.id),
    })
    .await?;
    let queue = queue::fake();
    let api = format!("/api/v1/services/{}/deploy", existing.service_id);

    let first = app
        .post(&api)
        .acting_as(&owner)
        .json(json!({ "request_id": "once" }))
        .await;
    first.assert_status(202);
    let id = first.json()["id"].clone();

    app.post(&api)
        .acting_as(&owner)
        .json(json!({ "request_id": "once" }))
        .await
        .assert_status(202)
        .assert_json_path("id", id);
    app.post(&api)
        .acting_as(&owner)
        .await
        .assert_status(409)
        .assert_json_path("code", "deployment_in_progress");
    app.post(format!("/services/{}/deploy", existing.service_id))
        .acting_as(&owner)
        .await
        .assert_status(409);

    queue.assert_pushed_times::<DeployService>(1);
    let audits = AuditLog::query()
        .filter(AuditLog::action.eq("deployment.triggered"))
        .count()
        .await?;
    assert_eq!(audits, 1);

    Ok(())
}

#[laravel::test]
async fn cancelled_deployments_are_never_run(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let other = user("other@example.com").await?;
    let deployment = deployment_for(&owner).await?;
    let url = format!("/api/v1/deployments/{}/cancel", deployment.id);

    app.post(&url).acting_as(&other).await.assert_not_found();
    app.post(&url)
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("status", "cancelled")
        .assert_json_path("done", true);
    app.post(&url)
        .acting_as(&owner)
        .await
        .assert_status(409)
        .assert_json_path("code", "deployment_finished");

    DeployService {
        deployment_id: deployment.id,
    }
    .handle()
    .await?;
    let deployment = Deployment::find_or_fail(deployment.id).await?;
    assert_eq!(deployment.status, DeploymentStatus::Cancelled);
    assert!(deployment.started_at.is_none());

    Ok(())
}

#[laravel::test]
async fn clearing_history_keeps_active_deployments_unless_forced(app: Application) -> laravel::Result<()> {
    let owner = user("owner@example.com").await?;
    let active = deployment_for(&owner).await?;
    let finished = create!(Deployment {
        service_id: active.service_id,
        status: DeploymentStatus::Succeeded,
    })
    .await?;
    let url = format!("/services/{}/deployments", active.service_id);

    app.delete(&url)
        .acting_as(&owner)
        .await
        .assert_redirect_to(format!("/services/{}", active.service_id));
    assert!(Deployment::find(finished.id).await?.is_none());
    assert!(Deployment::find(active.id).await?.is_some());

    app.delete(format!("{url}?force=true"))
        .acting_as(&owner)
        .await
        .assert_redirect_to(format!("/services/{}", active.service_id));
    assert!(Deployment::find(active.id).await?.is_none());

    Ok(())
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "API User",
        email: email,
        password: "password123",
    })
    .await
}

async fn deployment_for(user: &User) -> laravel::Result<Deployment> {
    let project = create!(Project {
        user_id: user.id,
        name: "api",
        slug: "api",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
    })
    .await?;
    create!(Deployment { service_id: service.id }).await
}

#[laravel::test]
async fn api_requests_without_credentials_are_unauthorized(app: Application) {
    app.get("/api/v1/deployments")
        .header("accept", "application/json")
        .await
        .assert_unauthorized();
}
