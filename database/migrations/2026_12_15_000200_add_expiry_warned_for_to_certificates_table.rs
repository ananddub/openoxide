use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("certificates", |table| {
            table.timestamp("expiry_warned_for").nullable();
        })
        .await
}
