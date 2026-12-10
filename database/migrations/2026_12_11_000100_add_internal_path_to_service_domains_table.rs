use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("service_domains", |table| {
            table.string("internal_path").nullable();
        })
        .await
}
