use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("service_backups", |table| {
            table.boolean("turn_off").default(false);
        })
        .await?;
    tx.schema()
        .alter("schedules", |table| {
            table.string("description").nullable();
            table.string("timezone").nullable();
        })
        .await
}
