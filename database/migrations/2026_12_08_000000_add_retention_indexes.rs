use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("server_metrics", |table| {
            table.index(["recorded_at"]);
        })
        .await?;

    tx.schema()
        .alter("agent_commands", |table| {
            table.index(["status", "created_at"]);
        })
        .await
}
