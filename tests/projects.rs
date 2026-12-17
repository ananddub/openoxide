use app::models::{Environment, Project, Service, ServiceKind, Tag, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn user_can_create_project(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Test User",
        email: "test@example.com",
        password: "password123",
    })
    .await?;

    let response = app
        .post("/projects")
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "my-saas",
            "description": "Core SaaS",
            "tag_names": ["api", "rust"]
        }))
        .await;

    response.assert_redirect_to("/projects");
    assert_eq!(Project::query().count().await?, 1);
    assert_eq!(Tag::query().count().await?, 2);

    let project = Project::query().first().await?.expect("project should exist");
    let loaded = Project::query().with(Project::tags).find(project.id).await?.unwrap();
    assert_eq!(loaded.tags.len(), 2);

    let update_res = app
        .patch(format!("/projects/{}", project.id))
        .acting_as(&user)
        .json(serde_json::json!({
            "name": "my-saas-v2",
            "description": "Updated workspace",
            "tag_names": ["api"]
        }))
        .await;
    update_res.assert_redirect_to("/projects");

    let updated = Project::query().with(Project::tags).find(project.id).await?.unwrap();
    assert_eq!(updated.name, "my-saas-v2");
    assert_eq!(updated.slug, "my-saas-v2");
    assert_eq!(updated.tags.len(), 1);

    app.delete(format!("/projects/{}", project.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/projects");

    assert!(Project::find(project.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn owner_can_save_and_clear_variables_in_an_environment_without_services(
    app: Application,
) -> laravel::Result<()> {
    let owner = create!(User {
        name: "Project Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await?;
    let other_user = create!(User {
        name: "Other User",
        email: "other@example.com",
        password: "password123",
    })
    .await?;

    app.post("/projects")
        .acting_as(&owner)
        .form([("name", "Empty Project")])
        .await
        .assert_redirect_to("/projects");

    let project = Project::query().first().await?.expect("project should exist");
    let environment = project.environments().first().await?.expect("environment should exist");
    assert_eq!(environment.services().count().await?, 0);

    let environment_url = format!("/environments/{}", environment.id);
    app.patch(&environment_url)
        .acting_as(&other_user)
        .form([("name", "hijacked")])
        .await
        .assert_status(403);
    app.patch(&environment_url)
        .acting_as(&owner)
        .form([("name", "staging"), ("description", "Pre-prod")])
        .await
        .assert_redirect_to(format!("/projects/{}", project.id));
    let renamed = Environment::find_or_fail(environment.id).await?;
    assert_eq!(renamed.name, "staging");
    assert_eq!(renamed.description.as_deref(), Some("Pre-prod"));

    let variables_url = format!("/environments/{}/variables", environment.id);
    let project_url = format!("/projects/{}", project.id);
    let variables = "APP_MODE=production\nEMPTY=\nTOKEN=a=b";
    app.patch(&variables_url)
        .acting_as(&other_user)
        .form([("env_vars", variables)])
        .await
        .assert_status(403);
    assert!(
        Environment::find_or_fail(environment.id)
            .await?
            .env_vars_encrypted
            .is_none()
    );

    app.patch(&variables_url)
        .acting_as(&owner)
        .form([("env_vars", variables)])
        .await
        .assert_redirect_to(&project_url);

    let response = app.get(&project_url).acting_as(&owner).await;
    response
        .assert_inertia()
        .component("ProjectShow")
        .equals("environments.0.has_env_vars", true)
        .missing("environments.0.env_vars");
    assert!(!response.text().contains("TOKEN=a=b"));

    app.get(&variables_url).acting_as(&other_user).await.assert_status(403);
    let revealed = app.get(&variables_url).acting_as(&owner).await;
    revealed.assert_ok().assert_header("cache-control", "no-store, private");
    assert_eq!(revealed.json()["env_vars"], variables);

    app.patch(&variables_url)
        .acting_as(&owner)
        .form([("env_vars", "")])
        .await
        .assert_redirect_to(&project_url);
    assert!(
        Environment::find_or_fail(environment.id)
            .await?
            .env_vars_encrypted
            .is_none()
    );

    Ok(())
}

#[laravel::test]
async fn project_list_summarizes_services_without_their_configuration(app: Application) -> laravel::Result<()> {
    let owner = create!(User {
        name: "Project Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await?;

    app.post("/projects")
        .acting_as(&owner)
        .form([("name", "Shop")])
        .await
        .assert_redirect_to("/projects");

    let project = Project::query().first().await?.expect("project should exist");
    create!(Service {
        project_id: project.id,
        name: "api",
        kind: ServiceKind::Compose,
        compose_yaml: "services: {}",
    })
    .await?;

    let response = app.get("/projects").acting_as(&owner).await;
    response
        .assert_inertia()
        .component("Projects")
        .equals("projects.0.environments_count", 1)
        .equals("projects.0.services_count", 1)
        .equals("projects.0.service_summaries.0.name", "api")
        .missing("projects.0.service_summaries.0.compose_yaml");

    Ok(())
}

#[laravel::test]
async fn an_environment_with_services_cannot_be_deleted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let project = create!(Project {
        user_id: user.id,
        name: "p",
        slug: "p",
    })
    .await?;
    create!(Environment {
        project_id: project.id,
        name: "production",
    })
    .await?;
    let staging = create!(Environment {
        project_id: project.id,
        name: "staging",
    })
    .await?;
    create!(Service {
        project_id: project.id,
        environment_id: Some(staging.id),
        name: "web",
        kind: ServiceKind::App,
    })
    .await?;

    app.delete(format!("/environments/{}", staging.id))
        .acting_as(&user)
        .await
        .assert_invalid(&["environment"]);
    assert!(Environment::find(staging.id).await?.is_some());

    Ok(())
}
