use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn history_is_not_encrypted_over_plain_http(app: Application) -> laravel::Result<()> {
    create!(User {
        name: "Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await?;

    let response = app.get("/login").await;
    response.assert_ok();
    assert!(!response.text().contains("encryptHistory"));
    Ok(())
}
