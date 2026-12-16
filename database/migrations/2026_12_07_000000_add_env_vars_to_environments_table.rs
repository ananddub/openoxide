use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("environments", |table| {
            table.long_text("env_vars_encrypted").nullable();
        })
        .await
}
