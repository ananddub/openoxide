use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.string("install_command").nullable();
            table.string("detected_framework").nullable();
        })
        .await
}
