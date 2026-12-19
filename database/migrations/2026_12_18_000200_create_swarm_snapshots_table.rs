use laravel::db::Transaction;

/// The latest structured Swarm state per server: what `/swarm` paints before any host is asked.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("swarm_snapshots", |table| {
            table.id();
            table.foreign_id("server_id").constrained().cascade_on_delete();
            table.text("state").nullable();
            table.text("error").nullable();
            table.timestamp("synced_at").nullable();
            table.timestamp("sync_until").nullable();

            table.unique(["server_id"]);
        })
        .await
}
