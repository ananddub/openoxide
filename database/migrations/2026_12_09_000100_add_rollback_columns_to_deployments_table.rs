use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("deployments", |table| {
            table.string("image_ref").nullable();
            table.long_text("compose_snapshot").nullable();
            table.boolean("rollbackable").default(false);
            table.big_integer("rollback_of_id").nullable();
        })
        .await
}
