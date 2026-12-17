use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            table.string("swarm_state").nullable();
            table.string("swarm_role").nullable();
            table.string("swarm_node_id").nullable();
            table.string("swarm_cluster_id").nullable().index();
            table.big_integer("swarm_manager_server_id").nullable();
            table.timestamp("swarm_checked_at").nullable();
        })
        .await
}
