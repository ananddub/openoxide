use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("service_domains", |table| {
            table.string("internal_path").nullable();
        })
        .await
}
