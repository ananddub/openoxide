use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("schedules", |table| {
            table.string("scope").default("service");
            table.foreign_id("server_id").nullable();
            table.text("script").nullable();
        })
        .await
}
