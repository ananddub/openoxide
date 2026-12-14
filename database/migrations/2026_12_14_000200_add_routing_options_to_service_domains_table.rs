use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("service_domains", |table| {
            table.string("custom_cert_resolver").nullable();
            table.string("custom_entrypoint").nullable();
            table.string("middlewares").nullable();
        })
        .await
}
