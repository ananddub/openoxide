use app::models::User;
use laravel::auth::ResetPasswordEmail;
use laravel::mail;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn owner() -> laravel::Result<User> {
    create!(User {
        name: "Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await
}

#[laravel::test]
async fn login_links_to_the_forgot_password_page(app: Application) -> laravel::Result<()> {
    owner().await?;

    app.get("/login").await.assert_ok();
    app.get("/forgot-password")
        .await
        .assert_inertia()
        .component("auth/ForgotPassword")
        .equals("mail_configured", false);
    Ok(())
}

#[laravel::test]
async fn without_mail_the_answer_is_the_same_for_every_email(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    owner().await?;

    let mut answers = Vec::new();
    for email in ["owner@example.com", "nobody@example.com"] {
        let response = app.post("/forgot-password").form([("email", email)]).await;
        response.assert_redirect();
        answers.push(response.session("status").cloned());
    }
    assert_eq!(answers[0], answers[1]);
    assert!(answers[0].is_some());
    assert!(mail.queued::<ResetPasswordEmail>().is_empty());
    Ok(())
}

fn mail_app() -> Application {
    app::testing::configure()
        .with_envs([("MAIL_MAILER", "resend"), ("RESEND_API_KEY", "test-key")])
        .create()
}

#[laravel::test(app = mail_app)]
async fn with_mail_a_reset_link_sets_a_new_password(app: Application) -> laravel::Result<()> {
    let mail = mail::fake();
    owner().await?;

    app.post("/forgot-password")
        .form([("email", "owner@example.com")])
        .await
        .assert_redirect();
    let emails = mail.queued::<ResetPasswordEmail>();
    let token = emails[0].mailable().token.clone();

    app.post("/reset-password")
        .form([
            ("token", token.as_str()),
            ("email", "owner@example.com"),
            ("password", "brand-new-password"),
            ("password_confirmation", "brand-new-password"),
        ])
        .await
        .assert_redirect_to("/login");

    app.post("/login")
        .form([("email", "owner@example.com"), ("password", "brand-new-password")])
        .await
        .assert_redirect_to("/projects");
    Ok(())
}

#[laravel::test]
async fn an_unknown_token_is_rejected(app: Application) -> laravel::Result<()> {
    owner().await?;

    app.post("/reset-password")
        .form([
            ("token", "bogus"),
            ("email", "owner@example.com"),
            ("password", "brand-new-password"),
            ("password_confirmation", "brand-new-password"),
        ])
        .await
        .assert_redirect();
    app.get("/reset-password/bogus?email=owner%40example.com")
        .await
        .assert_inertia()
        .component("auth/ResetPassword")
        .equals("valid", false);
    Ok(())
}
