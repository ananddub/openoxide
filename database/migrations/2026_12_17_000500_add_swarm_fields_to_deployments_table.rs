use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deployments", |table| {
            table.big_integer("swarm_service_version").nullable();
            table.string("swarm_update_state").nullable();
        })
        .await
}
