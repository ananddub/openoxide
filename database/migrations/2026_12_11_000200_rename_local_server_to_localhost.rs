use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE servers SET name = 'localhost' WHERE is_local = TRUE AND name = 'Host'")
        .statement()
        .await?;

    Ok(())
}
