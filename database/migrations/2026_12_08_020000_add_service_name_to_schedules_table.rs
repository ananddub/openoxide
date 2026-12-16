use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("schedules", |table| {
            table.string("service_name").nullable();
        })
        .await
}
