use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.string("template_id").nullable();
            table.string("template_logo").nullable();
        })
        .await
}
