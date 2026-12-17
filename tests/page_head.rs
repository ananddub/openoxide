use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn pages_describe_the_app_to_search_engines(app: Application) -> laravel::Result<()> {
    create!(User {
        name: "Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await?;

    let response = app.get("/login").await;

    response.assert_ok();
    assert!(response.text().contains("name=\"description\""));
    Ok(())
}
