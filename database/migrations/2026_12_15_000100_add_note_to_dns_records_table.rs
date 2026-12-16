use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("dns_records", |table| {
            table.string("note").nullable();
        })
        .await
}
