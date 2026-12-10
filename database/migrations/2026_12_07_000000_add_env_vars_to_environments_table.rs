use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("environments", |table| {
            table.long_text("env_vars_encrypted").nullable();
        })
        .await
}
