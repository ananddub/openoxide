use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn root_redirects_guest_to_login_and_user_to_projects(app: Application) -> laravel::Result<()> {
    app.get("/").await.assert_redirect_to("/login");

    let user = create!(User {
        name: "Test User",
        email: "root-redirect@example.com",
        password: "password123",
    })
    .await?;

    app.get("/").acting_as(&user).await.assert_redirect_to("/projects");
    app.get("/login").acting_as(&user).await.assert_redirect_to("/projects");

    for path in ["/dashboard", "/overview"] {
        app.get(path).await.assert_redirect_to("/projects");
        app.get(path).acting_as(&user).await.assert_redirect_to("/projects");
    }

    Ok(())
}
