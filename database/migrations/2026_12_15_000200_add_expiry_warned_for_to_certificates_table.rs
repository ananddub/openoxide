use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("certificates", |table| {
            table.timestamp("expiry_warned_for").nullable();
        })
        .await
}
