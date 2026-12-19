use laravel::db::Transaction;

/// Names stay unique, but per workspace, so one user can reuse a name in another workspace.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("vault_providers", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("registries", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("git_providers", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("mail_providers", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("tags", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("destinations", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("schedules", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("notification_channels", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("dns_providers", |table| {
            table.drop_unique(["user_id", "name"]);
            table.unique(["workspace_id", "name"]);
        })
        .await?;

    tx.schema()
        .alter("projects", |table| {
            table.drop_unique(["user_id", "slug"]);
            table.unique(["workspace_id", "slug"]);
        })
        .await
}
