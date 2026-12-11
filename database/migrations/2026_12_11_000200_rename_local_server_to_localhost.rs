use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("UPDATE servers SET name = 'localhost' WHERE is_local = TRUE AND name = 'Host'")
        .statement()
        .await?;

    Ok(())
}
