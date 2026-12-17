use app::models::User;
use laravel::model::create;
use laravel::testing::prelude::*;

/// With no users `/login` redirects to registration.
async fn with_a_user() -> laravel::Result<()> {
    create!(User {
        name: "Owner",
        email: "headers@example.com",
        password: "password123",
    })
    .await?;
    Ok(())
}

#[laravel::test]
async fn html_pages_are_private_and_carry_a_content_security_policy(app: Application) -> laravel::Result<()> {
    with_a_user().await?;
    let response = app.get("/login").await;

    response
        .assert_ok()
        .assert_header("cache-control", "no-store, private")
        .assert_header_contains("content-security-policy", "frame-ancestors 'none'")
        .assert_header_contains("content-security-policy", "img-src 'self' data: blob: https:;")
        .assert_header_contains("content-security-policy", "form-action 'self' https:;")
        .assert_header_contains("content-security-policy", "object-src 'none'")
        .assert_header_contains("content-security-policy", "base-uri 'self'")
        .assert_header_contains("content-security-policy", "connect-src 'self' ws: wss:")
        .assert_header("x-content-type-options", "nosniff");
    Ok(())
}

#[laravel::test]
async fn strict_transport_security_is_sent_over_https_only(app: Application) -> laravel::Result<()> {
    with_a_user().await?;
    app.get("/login")
        .await
        .assert_header_missing("strict-transport-security");

    app.get("https://localhost/login")
        .await
        .assert_header_contains("strict-transport-security", "max-age=31536000");
    Ok(())
}
