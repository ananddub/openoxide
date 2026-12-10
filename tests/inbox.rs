use app::models::{InAppNotification, NotificationLevel, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn the_inbox_lists_only_my_notifications_and_marks_them_read(app: Application) -> laravel::Result<()> {
    let owner = user("inbox@example.com").await?;
    let other = user("other-inbox@example.com").await?;
    InAppNotification::push(owner.id, NotificationLevel::Success, "first", "ok", None).await;
    InAppNotification::push(owner.id, NotificationLevel::Success, "first", "ok", None).await;
    InAppNotification::push(
        owner.id,
        NotificationLevel::Error,
        "second",
        "broke",
        Some("/schedules"),
    )
    .await;
    InAppNotification::push(other.id, NotificationLevel::Success, "theirs", "ok", None).await;

    app.get("/notifications")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("unread_count", 2)
        .assert_json_count_at("results", 2)
        .assert_json_path("results.0.title", "second");

    let mine = InAppNotification::query()
        .filter(InAppNotification::title.eq("first"))
        .first()
        .await?
        .expect("notification");
    app.patch(format!("/notifications/{}/read", mine.id))
        .acting_as(&other)
        .await
        .assert_not_found();
    app.patch(format!("/notifications/{}/read", mine.id))
        .acting_as(&owner)
        .await
        .assert_status(204);
    app.get("/notifications")
        .acting_as(&owner)
        .await
        .assert_json_path("unread_count", 1);

    app.post("/notification-reads")
        .acting_as(&owner)
        .await
        .assert_status(204);
    app.get("/notifications")
        .acting_as(&owner)
        .await
        .assert_json_path("unread_count", 0);
    app.get("/notifications")
        .acting_as(&other)
        .await
        .assert_json_path("unread_count", 1);

    Ok(())
}

async fn user(email: &str) -> laravel::Result<User> {
    create!(User {
        name: "Inbox User",
        email: email,
        password: "password123",
    })
    .await
}
