use laravel::db::Transaction;

/// Logs live as files under `storage/app/logs`; the tables keep only the file's path.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for (table, column) in [
        ("deployments", "logs"),
        ("server_setups", "output"),
        ("agent_commands", "output"),
        ("schedule_runs", "output"),
        ("service_backup_runs", "output"),
    ] {
        tx.schema()
            .alter(table, |table| {
                table.drop_column(column);
            })
            .await?;
        tx.schema()
            .alter(table, |table| {
                table.string("log_path").nullable();
            })
            .await?;
    }
    Ok(())
}
