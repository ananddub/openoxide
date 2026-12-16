use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deployments", |table| {
            table.string("request_id").nullable();
            table.unique(["service_id", "request_id"]);
        })
        .await
}
