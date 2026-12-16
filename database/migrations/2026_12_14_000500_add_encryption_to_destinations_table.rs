use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.boolean("encryption_enabled").default(false);
            table.text("encryption_key").nullable();
        })
        .await
}
