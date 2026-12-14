use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.boolean("encryption_enabled").default(false);
            table.text("encryption_key").nullable();
        })
        .await
}
