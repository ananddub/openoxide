use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("dns_records", |table| {
            table.string("note").nullable();
        })
        .await
}
