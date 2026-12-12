use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn registration_is_only_open_until_the_first_user_exists(app: Application) -> laravel::Result<()> {
    app.get("/register").await.assert_ok();

    app.post("/register")
        .json(&serde_json::json!({
            "name": "First",
            "email": "first@example.com",
            "password": "password123",
            "password_confirmation": "password123",
        }))
        .await
        .assert_redirect_to("/projects");
    assert_eq!(User::query().count().await?, 1);

    app.get("/register").await.assert_redirect_to("/login");
    app.post("/register")
        .json(&serde_json::json!({
            "name": "Second",
            "email": "second@example.com",
            "password": "password123",
            "password_confirmation": "password123",
        }))
        .await
        .assert_status(403);
    assert_eq!(User::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn login_page_only_offers_registration_without_users(app: Application) -> laravel::Result<()> {
    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canRegister", true);

    create!(User {
        name: "Owner",
        email: "owner@example.com",
        password: "password123"
    })
    .await?;

    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("canRegister", false);
    Ok(())
}
