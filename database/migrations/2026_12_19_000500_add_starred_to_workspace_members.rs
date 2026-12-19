use laravel::db::Transaction;

/// Starring is per member: each user pins their own workspaces to the top of the switcher.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("workspace_members", |table| {
            table.boolean("starred").default(false);
        })
        .await?;

    Ok(())
}
