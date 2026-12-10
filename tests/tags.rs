use app::models::{Tag, User};
use laravel::model::create;
use laravel::testing::prelude::*;

#[laravel::test]
async fn user_can_manage_tags(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Tag Owner",
        email: "tags@example.com",
        password: "password123",
    })
    .await?;

    let other = create!(User {
        name: "Other User",
        email: "other-tags@example.com",
        password: "password123",
    })
    .await?;

    app.get("/tags").acting_as(&user).await.assert_ok();

    app.post("/tags")
        .acting_as(&user)
        .form([
            ("name", "production"),
            ("color", "#10b981"),
            ("description", "Prod workloads"),
        ])
        .await
        .assert_redirect_to("/tags");

    let tag = Tag::query()
        .filter(Tag::user_id.eq(user.id))
        .first()
        .await?
        .expect("tag should exist");

    assert_eq!(tag.name, "production");
    assert_eq!(tag.color, "#10b981");

    app.patch(format!("/tags/{}", tag.id))
        .acting_as(&user)
        .form([("name", "prod-eu"), ("color", "#3b82f6"), ("description", "EU cluster")])
        .await
        .assert_redirect_to("/tags");

    let updated = Tag::find(tag.id).await?.unwrap();
    assert_eq!(updated.name, "prod-eu");
    assert_eq!(updated.color, "#3b82f6");

    app.delete(format!("/tags/{}", tag.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    app.delete(format!("/tags/{}", tag.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/tags");

    assert!(Tag::find(tag.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn tag_names_are_unique_per_user(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await?;
    let other = create!(User {
        name: "Other",
        email: "other@example.com",
        password: "password123",
    })
    .await?;

    for owner in [&user, &other] {
        app.post("/tags")
            .acting_as(owner)
            .form([("name", "prod")])
            .await
            .assert_redirect_to("/tags");
    }

    app.post("/tags")
        .acting_as(&user)
        .form([("name", " prod ")])
        .await
        .assert_invalid(&["name"]);

    let tag = Tag::query()
        .filter(Tag::user_id.eq(user.id))
        .first()
        .await?
        .expect("tag should exist");

    app.patch(format!("/tags/{}", tag.id))
        .acting_as(&user)
        .form([("name", "prod"), ("color", "#10b981")])
        .await
        .assert_redirect_to("/tags");

    Ok(())
}
