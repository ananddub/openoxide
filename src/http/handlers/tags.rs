use laravel::auth::Authenticated;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::events::AuditRecorded;
use crate::http::dto::tags::SaveTag;
use crate::models::{Tag, TagPolicy, User, Workspace};

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let workspace = Workspace::active(&user).await?;
    let scope = workspace.scope();
    let tags = Tag::query()
        .filter(crate::in_workspace!(Tag, scope))
        .order_by(Tag::id.desc())
        .get()
        .await?;

    Ok(inertia::render("Tags", props! { tags => tags }))
}

pub async fn store(Authenticated(user): Authenticated<User>, Valid(form): Valid<SaveTag>) -> laravel::Result<Redirect> {
    let workspace = Workspace::active(&user).await?;
    let name = form.name.as_str();
    let color = form.color.as_deref().unwrap_or("#3b82f6");

    create!(Tag {
        user_id: user.id,
        workspace_id: Some(workspace.id()),
        name: name,
        color: color,
        description: form.description.as_deref(),
    })
    .await?;

    AuditRecorded::emit(&user, "tag.created", "settings", "tag", Some(&form.name), None).await;

    Ok(redirect!(index).with("status", "Tag created."))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut tag: Tag,
    Valid(form): Valid<SaveTag>,
) -> laravel::Result<Redirect> {
    user.authorize(TagPolicy::update, &tag).await?;

    let name = form.name.as_str();
    let color = form.color.as_deref().unwrap_or("#3b82f6");

    update!(tag {
        name: name,
        color: color,
        description: form.description.as_deref(),
    })
    .await?;

    AuditRecorded::emit(&user, "tag.updated", "settings", "tag", Some(&tag.name), None).await;

    Ok(redirect!(index).with("status", "Tag updated."))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, tag: Tag) -> laravel::Result<Redirect> {
    user.authorize(TagPolicy::delete, &tag).await?;
    let name = tag.name.clone();
    tag.delete().await?;

    AuditRecorded::emit(&user, "tag.deleted", "settings", "tag", Some(&name), None).await;

    Ok(redirect!(index).with("status", "Tag deleted."))
}
