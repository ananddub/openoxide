use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.big_integer("server_id").nullable().change();
        })
        .await
}
