use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            table.string("agent_status").default("disconnected");
            table.timestamp("agent_connected_at").nullable();
            table.timestamp("last_heartbeat_at").nullable();
            table.string("agent_arch").nullable();
            table.string("agent_sha256").nullable();
            table.string("agent_desired_version").nullable();
            table.string("agent_instance_id").nullable();
            table.timestamp("stale_alerted_at").nullable();
            table.index(["last_heartbeat_at"]);
        })
        .await
}
