use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("service_backups", |table| {
            table.string("run_id").nullable();
            table.text("last_output").nullable();
            table.string("last_object_key").nullable();
        })
        .await
}
