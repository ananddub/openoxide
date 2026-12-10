use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deployments", |table| {
            table.string("request_id").nullable();
            table.unique(["service_id", "request_id"]);
        })
        .await
}
