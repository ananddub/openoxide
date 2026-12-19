use laravel::db::Transaction;

/// Only the path of the photo kept on the storage disk lives in the database, never its bytes.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("workspaces", |table| {
            table.string("photo_path").nullable();
        })
        .await?;

    Ok(())
}
