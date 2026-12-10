use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE servers SET name = 'Host' WHERE is_local = TRUE AND name = 'Local server'")
        .statement()
        .await?;

    Ok(())
}
