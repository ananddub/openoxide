use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.big_integer("ssh_key_id").nullable();
        })
        .await
}
