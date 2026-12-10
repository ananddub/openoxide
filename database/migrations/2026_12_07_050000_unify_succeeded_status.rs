use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "UPDATE deployments SET status = 'succeeded' WHERE status = 'success'",
        "UPDATE server_setups SET status = 'succeeded' WHERE status = 'success'",
        "UPDATE service_backups SET last_status = 'succeeded' WHERE last_status = 'completed'",
        "UPDATE schedules SET last_status = 'succeeded' WHERE last_status = 'success'",
        "UPDATE schedules SET last_status = NULL WHERE last_status NOT IN ('queued', 'running', 'succeeded', 'failed')",
    ] {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
