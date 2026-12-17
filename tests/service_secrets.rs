use app::models::{Project, Service, ServiceKind, User};
use laravel::model::create;
use laravel::testing::prelude::*;

const ENV_SECRET: &str = "NEXTAUTH_SECRET=hunter2-env-secret";
const DB_SECRET: &str = "hunter2-db-secret";

async fn owner_with_database(email: &str) -> laravel::Result<(User, Service)> {
    let user = create!(User {
        name: "Owner",
        email: email,
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "core",
        slug: "core",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "db",
        kind: ServiceKind::Database,
        db_kind: Some("postgres"),
        db_password_encrypted: Some(DB_SECRET),
        env_vars_encrypted: Some(ENV_SECRET),
    })
    .await?;
    Ok((user, service))
}

#[laravel::test]
async fn service_pages_never_embed_secrets(app: Application) -> laravel::Result<()> {
    let (user, service) = owner_with_database("secrets@example.com").await?;

    for url in [format!("/services/{}", service.id), "/projects/1".to_string()] {
        let page = app.get(&url).acting_as(&user).await;
        page.assert_ok();
        let body = page.text();
        assert!(!body.contains(DB_SECRET), "{url} leaked the database password");
        assert!(!body.contains("hunter2-env-secret"), "{url} leaked env vars");
    }

    app.get(format!("/services/{}", service.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("ServiceShow")
        .equals("service.has_db_password", true)
        .equals("service.has_env_vars", true)
        .missing("service.db_password")
        .missing("service.env_vars");
    Ok(())
}

#[laravel::test]
async fn secrets_are_revealed_to_the_owner_only(app: Application) -> laravel::Result<()> {
    let (user, service) = owner_with_database("owner-secrets@example.com").await?;
    let stranger = create!(User {
        name: "Stranger",
        email: "stranger-secrets@example.com",
        password: "password123",
    })
    .await?;
    let url = format!("/services/{}/secrets", service.id);

    app.get(&url).await.assert_redirect_to("/login");
    app.get(&url).acting_as(&stranger).await.assert_forbidden();

    let response = app.get(&url).acting_as(&user).await;
    response.assert_ok().assert_header("cache-control", "no-store, private");
    let data = response.json();
    assert_eq!(data["db_password"], DB_SECRET);
    assert_eq!(data["env_vars"], ENV_SECRET);
    Ok(())
}
