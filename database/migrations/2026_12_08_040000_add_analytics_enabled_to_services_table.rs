use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.boolean("analytics_enabled").default(false);
            table.timestamp("analytics_enabled_at").nullable();
        })
        .await
}
