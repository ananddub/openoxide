use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("server_metrics", |table| {
            table.id();
            table.foreign_id("server_id").constrained().cascade_on_delete();
            table.double("cpu_percent");
            table.big_integer("mem_used");
            table.big_integer("mem_total");
            table.big_integer("disk_used");
            table.big_integer("disk_total");
            table.double("load1");
            table.big_integer("net_rx").default(0);
            table.big_integer("net_tx").default(0);
            table.integer("containers_running").default(0);
            table.timestamp("recorded_at");

            table.index(["server_id", "recorded_at"]);
        })
        .await
}
