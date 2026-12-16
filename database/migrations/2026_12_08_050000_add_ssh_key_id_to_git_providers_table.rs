use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("git_providers", |table| {
            table.foreign_id("ssh_key_id").nullable().constrained().null_on_delete();
        })
        .await
}
