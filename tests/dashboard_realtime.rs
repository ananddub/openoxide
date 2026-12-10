use app::events::DashboardInvalidated;
use app::models::{Tag, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

fn reverb_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "test-app"),
            ("REVERB_APP_KEY", "test-key"),
            ("REVERB_APP_SECRET", "test-secret"),
        ])
        .create()
}

#[laravel::test(app = reverb_app)]
async fn dashboard_channels_are_private_to_each_user(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let channel = format!("private-user.{}", owner.id);
    let credentials = [("channel_name", channel.as_str()), ("socket_id", "1234.5678")];

    app.post("/broadcasting/auth")
        .form(credentials)
        .await
        .assert_forbidden();
    app.post("/broadcasting/auth")
        .acting_as(&other)
        .form(credentials)
        .await
        .assert_forbidden();
    app.post("/broadcasting/auth")
        .acting_as(&owner)
        .form(credentials)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = reverb_app)]
async fn dashboard_presence_identifies_authenticated_login_sessions(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let credentials = [("channel_name", "presence-dashboard"), ("socket_id", "1234.5678")];

    app.post("/broadcasting/auth")
        .form(credentials)
        .await
        .assert_forbidden();

    let login = [("email", user.email.as_str()), ("password", "password")];
    let first_login = app.post("/login").form(login).await;
    first_login.assert_redirect_to("/projects");
    let second_login = app.post("/login").form(login).await;
    second_login.assert_redirect_to("/projects");

    let mut members = Vec::new();
    for (login, socket) in [
        (&first_login, "1234.5678"),
        (&first_login, "1234.5679"),
        (&second_login, "1234.5680"),
    ] {
        let response = app
            .post("/broadcasting/auth")
            .with_cookies_from(login)
            .form([("channel_name", "presence-dashboard"), ("socket_id", socket)])
            .await;
        response.assert_ok();
        let authorization: serde_json::Value = response.json();
        members.push(serde_json::from_str::<serde_json::Value>(
            authorization["channel_data"].as_str().unwrap(),
        )?);
    }

    assert_eq!(
        members[0]["user_info"],
        json!({ "id": user.id, "name": user.name, "session_id": members[0]["user_id"] }),
    );
    assert_eq!(members[0]["user_id"], members[1]["user_id"]);
    assert_ne!(members[0]["user_id"], members[2]["user_id"]);
    assert_ne!(members[0]["user_id"], user.id.to_string());

    Ok(())
}

#[laravel::test]
async fn dashboard_invalidations_follow_successful_model_commits(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let broadcasts = laravel::broadcast::fake();

    let rolled_back: laravel::Result<()> = laravel::db::transaction(async |_| {
        create!(Tag {
            user_id: user.id,
            name: "rolled-back"
        })
        .await?;
        broadcasts.assert_nothing_broadcasted();
        Err(laravel::Error::msg("roll back the tag"))
    })
    .await;
    assert!(rolled_back.is_err());
    broadcasts.assert_nothing_broadcasted();

    let tag = laravel::db::transaction(async |_| {
        let tag = create!(Tag {
            user_id: user.id,
            name: "committed"
        })
        .await?;
        broadcasts.assert_nothing_broadcasted();
        Ok(tag)
    })
    .await?;

    broadcasts.assert_broadcasted_times::<DashboardInvalidated>(1);
    let records = broadcasts.broadcast_named("dashboard.invalidated");
    assert_eq!(records[0].channels, [format!("private-user.{}", user.id)]);
    assert_eq!(
        records[0].payload,
        json!({ "scope": "tags", "id": tag.id, "project_id": null, "service_id": null })
    );

    Ok(())
}
