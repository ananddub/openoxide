use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_commands", |table| {
            table.string("owner").nullable();
            table.timestamp("lease_until").nullable();
        })
        .await?;

    tx.schema()
        .alter("servers", |table| {
            table.string("operation_owner").nullable();
            table.timestamp("operation_lease_until").nullable();
            table.integer("recovery_attempts").default(0);
            table.timestamp("next_recovery_at").nullable();
        })
        .await?;

    tx.schema()
        .alter("schedules", |table| {
            table.string("run_id").nullable();
        })
        .await
}
