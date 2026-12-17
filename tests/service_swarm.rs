//! The Swarm settings, scale and rollback endpoints: who may call them, what they refuse before
//! reaching Docker, and the shape of validation errors the settings sheet renders per field.

use app::models::{DeployMode, Project, Server, Service, ServiceKind, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;

struct Fixture {
    owner: User,
    stranger: User,
    service: Service,
}

async fn fixture(kind: ServiceKind, mode: DeployMode) -> laravel::Result<Fixture> {
    let owner = create!(User {
        name: "Owner",
        email: "svc-swarm-owner@example.com",
        password: "password123",
    })
    .await?;
    let stranger = create!(User {
        name: "Stranger",
        email: "svc-swarm-stranger@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "p",
        slug: "svc-swarm",
        description: None::<String>,
    })
    .await?;
    let mut service = create!(Service {
        project_id: project.id,
        name: "web",
        kind: kind,
        port: 8080,
    })
    .await?;
    update!(service { deploy_mode: mode }).await?;

    Ok(Fixture {
        owner,
        stranger,
        service,
    })
}

async fn server_in_swarm(owner: &User, role: Option<&str>) -> laravel::Result<Server> {
    let mut server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.7",
    })
    .await?;
    update!(server {
        swarm_role: role,
        swarm_state: role.map(|_| "active"),
    })
    .await?;
    Ok(server)
}

#[laravel::test]
async fn swarm_endpoints_need_a_session(app: Application) {
    app.get("/services/1/swarm").await.assert_redirect_to("/login");
    app.get("/services/1/swarm/tasks").await.assert_redirect_to("/login");
    app.put("/services/1/swarm").json(json!({})).await.assert_unauthorized();
    app.patch("/services/1/swarm/placement")
        .json(json!(null))
        .await
        .assert_unauthorized();
    app.post("/services/1/scalings")
        .json(json!({ "replicas": 2 }))
        .await
        .assert_unauthorized();
    app.post("/services/1/swarm/rollbacks")
        .json(json!({}))
        .await
        .assert_unauthorized();
}

#[laravel::test]
async fn another_users_service_is_off_limits(app: Application) -> laravel::Result<()> {
    let f = fixture(ServiceKind::App, DeployMode::Swarm).await?;
    let base = format!("/services/{}", f.service.id);

    app.get(format!("{base}/swarm"))
        .acting_as(&f.stranger)
        .await
        .assert_forbidden();
    app.put(format!("{base}/swarm"))
        .acting_as(&f.stranger)
        .json(json!({ "settings": {} }))
        .await
        .assert_forbidden();
    app.patch(format!("{base}/swarm/placement"))
        .acting_as(&f.stranger)
        .json(json!(null))
        .await
        .assert_forbidden();
    app.post(format!("{base}/scalings"))
        .acting_as(&f.stranger)
        .json(json!({ "replicas": 2 }))
        .await
        .assert_forbidden();
    app.get(format!("{base}/swarm/tasks"))
        .acting_as(&f.stranger)
        .await
        .assert_forbidden();
    app.post(format!("{base}/swarm/rollbacks"))
        .acting_as(&f.stranger)
        .json(json!({}))
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test]
async fn a_standalone_service_has_no_swarm_settings_to_change(app: Application) -> laravel::Result<()> {
    let f = fixture(ServiceKind::App, DeployMode::Standalone).await?;
    let base = format!("/services/{}", f.service.id);

    app.put(format!("{base}/swarm"))
        .acting_as(&f.owner)
        .json(json!({ "settings": {} }))
        .await
        .assert_conflict();
    app.post(format!("{base}/scalings"))
        .acting_as(&f.owner)
        .json(json!({ "replicas": 2 }))
        .await
        .assert_conflict();
    let shown = app.get(format!("{base}/swarm")).acting_as(&f.owner).await;
    shown.assert_ok();
    assert_eq!(shown.json()["deploy_mode"], "standalone");
    Ok(())
}

#[laravel::test]
async fn invalid_settings_are_rejected_per_field_and_valid_ones_are_kept(app: Application) -> laravel::Result<()> {
    let f = fixture(ServiceKind::App, DeployMode::Swarm).await?;
    let url = format!("/services/{}/swarm", f.service.id);

    let rejected = app
        .put(&url)
        .acting_as(&f.owner)
        .json(json!({ "settings": { "placement": { "Constraints": ["not a constraint"] } } }))
        .await;
    rejected.assert_unprocessable();
    let body = rejected.json();
    let fields = body["errors"].as_object().expect("errors keyed by field");
    assert!(fields.keys().any(|key| key.starts_with("placement")), "{body}");

    let unknown = app
        .put(&url)
        .acting_as(&f.owner)
        .json(json!({ "settings": { "nope": 1 } }))
        .await;
    unknown.assert_unprocessable();

    let saved = app
        .put(&url)
        .acting_as(&f.owner)
        .json(json!({ "settings": {
            "mode": { "Replicated": { "Replicas": 3 } },
            "update_config": { "Order": "stop-first" },
        } }))
        .await;
    saved.assert_ok();
    assert_eq!(saved.json()["settings"]["update_config"]["Order"], "stop-first");
    let service = Service::find_or_fail(f.service.id).await?;
    assert_eq!(
        service.swarm().unwrap().update_config.unwrap().order.as_deref(),
        Some("stop-first")
    );
    Ok(())
}

#[laravel::test]
async fn one_section_is_replaced_or_cleared_without_touching_the_rest(app: Application) -> laravel::Result<()> {
    let f = fixture(ServiceKind::App, DeployMode::Swarm).await?;
    let base = format!("/services/{}/swarm", f.service.id);
    app.put(&base)
        .acting_as(&f.owner)
        .json(json!({ "settings": { "labels": { "team": "a" } } }))
        .await
        .assert_ok();

    let replaced = app
        .patch(format!("{base}/restart_policy"))
        .acting_as(&f.owner)
        .json(json!({ "Condition": "on-failure", "MaxAttempts": 3 }))
        .await;
    replaced.assert_ok();
    let view = replaced.json();
    assert_eq!(view["settings"]["restart_policy"]["MaxAttempts"], 3);
    assert_eq!(view["settings"]["labels"]["team"], "a");

    let cleared = app
        .patch(format!("{base}/restart_policy"))
        .acting_as(&f.owner)
        .json(json!(null))
        .await;
    cleared.assert_ok();
    assert!(cleared.json()["settings"]["restart_policy"].is_null());

    app.patch(format!("{base}/not_a_section"))
        .acting_as(&f.owner)
        .json(json!({}))
        .await
        .assert_not_found();
    // MaxAttempts only makes sense for on-failure.
    app.patch(format!("{base}/restart_policy"))
        .acting_as(&f.owner)
        .json(json!({ "Condition": "any", "MaxAttempts": 3 }))
        .await
        .assert_unprocessable();
    Ok(())
}

#[laravel::test]
async fn databases_stay_on_one_replica_and_scaling_is_bounded(app: Application) -> laravel::Result<()> {
    let db = fixture(ServiceKind::Database, DeployMode::Swarm).await?;
    let scale = format!("/services/{}/scalings", db.service.id);

    app.post(&scale)
        .acting_as(&db.owner)
        .json(json!({ "replicas": 2 }))
        .await
        .assert_unprocessable();
    app.post(&scale)
        .acting_as(&db.owner)
        .json(json!({ "replicas": 5000 }))
        .await
        .assert_unprocessable();
    Ok(())
}

#[laravel::test]
async fn swarm_can_only_be_chosen_on_a_server_that_is_in_one(app: Application) -> laravel::Result<()> {
    let f = fixture(ServiceKind::App, DeployMode::Standalone).await?;
    let plain = server_in_swarm(&f.owner, None).await?;
    let url = format!("/services/{}", f.service.id);

    let refused = app
        .patch(&url)
        .acting_as(&f.owner)
        .json(json!({ "server_id": plain.id, "deploy_mode": "swarm" }))
        .await;
    refused.assert_conflict();
    assert_eq!(
        Service::find_or_fail(f.service.id).await?.deploy_mode,
        DeployMode::Standalone
    );

    let mut manager = server_in_swarm(&f.owner, Some("manager")).await?;
    update!(manager { name: "manager" }).await?;
    app.patch(&url)
        .acting_as(&f.owner)
        .json(json!({ "server_id": manager.id, "deploy_mode": "swarm" }))
        .await
        .assert_redirect();
    assert_eq!(
        Service::find_or_fail(f.service.id).await?.deploy_mode,
        DeployMode::Swarm
    );

    // Compose services pick Swarm through the STACK type instead.
    let compose = fixture_compose(&f.owner).await?;
    app.patch(format!("/services/{}", compose.id))
        .acting_as(&f.owner)
        .json(json!({ "server_id": manager.id, "deploy_mode": "swarm" }))
        .await
        .assert_unprocessable();
    Ok(())
}

async fn fixture_compose(owner: &User) -> laravel::Result<Service> {
    let project = Project::query()
        .filter(Project::user_id.eq(owner.id))
        .first()
        .await?
        .expect("the fixture project");
    create!(Service {
        project_id: project.id,
        name: "stack",
        kind: ServiceKind::Compose,
        port: 80,
    })
    .await
}

async fn created_mode(app: &Application, f: &Fixture, server: &Server, kind: &str) -> laravel::Result<DeployMode> {
    let name = format!("new-{kind}-{}", server.id);
    app.post(format!("/projects/{}/services", f.service.project_id))
        .acting_as(&f.owner)
        .json(json!({ "server_id": server.id, "name": name, "kind": kind }))
        .await;
    let service = Service::query()
        .filter(Service::name.eq(name))
        .first()
        .await?
        .expect("service should exist");
    Ok(service.deploy_mode)
}

#[laravel::test]
async fn new_services_default_to_swarm_only_on_a_swarm_manager(app: Application) -> laravel::Result<()> {
    let f = fixture(ServiceKind::App, DeployMode::Standalone).await?;
    let manager = server_in_swarm(&f.owner, Some("manager")).await?;
    let mut plain = server_in_swarm(&f.owner, None).await?;
    // A fresh check means the panel does not probe the unreachable test host.
    update!(plain {
        swarm_checked_at: Some(laravel::now())
    })
    .await?;

    for kind in ["app", "database"] {
        assert_eq!(created_mode(&app, &f, &manager, kind).await?, DeployMode::Swarm);
        assert_eq!(created_mode(&app, &f, &plain, kind).await?, DeployMode::Standalone);
    }
    assert_eq!(
        created_mode(&app, &f, &manager, "compose").await?,
        DeployMode::Standalone
    );
    Ok(())
}
