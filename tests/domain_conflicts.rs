use app::models::{Project, Server, Service, ServiceDomain, ServiceKind, User};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn service_on(server: &Server, user: &User, name: &str) -> laravel::Result<Service> {
    let project = create!(Project {
        user_id: user.id,
        name: name,
        slug: name,
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: name,
        kind: ServiceKind::App,
        branch: "main",
        port: 3000,
    })
    .await?;

    Ok(service)
}

async fn user_and_server() -> laravel::Result<(User, Server)> {
    let user = create!(User {
        name: "Owner",
        email: "domains@example.com",
        password: "password123",
    })
    .await?;
    let server = create!(Server {
        user_id: user.id,
        name: "node",
        host: "10.0.0.2",
    })
    .await?;

    Ok((user, server))
}

#[laravel::test]
async fn another_service_cannot_take_over_a_host_and_path_already_routed(app: Application) -> laravel::Result<()> {
    let (user, server) = user_and_server().await?;
    let first = service_on(&server, &user, "first").await?;
    let second = service_on(&server, &user, "second").await?;
    create!(ServiceDomain {
        service_id: first.id,
        host: "Shop.Example.com",
        path: "/",
        port: 3000,
    })
    .await?;

    app.post(format!("/services/{}/domains", second.id))
        .acting_as(&user)
        .json(serde_json::json!({ "host": "shop.example.com" }))
        .await
        .assert_invalid(&["host"]);

    app.post(format!("/services/{}/domains", second.id))
        .acting_as(&user)
        .json(serde_json::json!({ "host": "shop.example.com", "path": "/api" }))
        .await
        .assert_redirect_to(format!("/services/{}", second.id));

    let routed = ServiceDomain::query()
        .filter(ServiceDomain::service_id.eq(first.id))
        .get()
        .await?;
    assert_eq!(routed.len(), 1);

    Ok(())
}

#[laravel::test]
async fn editing_a_domain_into_a_taken_route_is_refused_but_saving_it_unchanged_is_not(
    app: Application,
) -> laravel::Result<()> {
    let (user, server) = user_and_server().await?;
    let first = service_on(&server, &user, "first").await?;
    let second = service_on(&server, &user, "second").await?;
    create!(ServiceDomain {
        service_id: first.id,
        host: "a.example.com",
        path: "/",
        port: 3000,
    })
    .await?;
    let other = create!(ServiceDomain {
        service_id: second.id,
        host: "b.example.com",
        path: "/",
        port: 3000,
    })
    .await?;

    app.patch(format!("/service-domains/{}", other.id))
        .acting_as(&user)
        .json(serde_json::json!({ "host": "a.example.com" }))
        .await
        .assert_invalid(&["host"]);

    app.patch(format!("/service-domains/{}", other.id))
        .acting_as(&user)
        .json(serde_json::json!({ "host": "b.example.com", "port": 4000 }))
        .await
        .assert_redirect_to(format!("/services/{}", second.id));

    Ok(())
}

#[laravel::test]
async fn the_same_host_on_another_server_is_not_a_conflict(app: Application) -> laravel::Result<()> {
    let (user, server) = user_and_server().await?;
    let elsewhere = create!(Server {
        user_id: user.id,
        name: "other",
        host: "10.0.0.3",
    })
    .await?;
    let first = service_on(&server, &user, "first").await?;
    let second = service_on(&elsewhere, &user, "second").await?;
    create!(ServiceDomain {
        service_id: first.id,
        host: "shop.example.com",
        path: "/",
        port: 3000,
    })
    .await?;

    app.post(format!("/services/{}/domains", second.id))
        .acting_as(&user)
        .json(serde_json::json!({ "host": "shop.example.com" }))
        .await
        .assert_redirect_to(format!("/services/{}", second.id));

    Ok(())
}
