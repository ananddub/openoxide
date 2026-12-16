use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("schedules", |table| {
            table.string("scope").default("service");
            table.foreign_id("server_id").nullable();
            table.text("script").nullable();
        })
        .await
}
