use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.double("stats_cpu_percent").nullable();
            table.big_integer("stats_mem_used").nullable();
            table.big_integer("stats_mem_limit").nullable();
            table.timestamp("stats_at").nullable();
        })
        .await
}
