use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.boolean("analytics_enabled").default(false);
            table.timestamp("analytics_enabled_at").nullable();
        })
        .await
}
