use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE servers SET name = 'Host' WHERE is_local = TRUE AND name = 'Local server'")
        .statement()
        .await?;

    Ok(())
}
