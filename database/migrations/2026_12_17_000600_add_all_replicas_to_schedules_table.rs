use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("schedules", |table| {
            table.boolean("all_replicas").default(false);
        })
        .await
}
