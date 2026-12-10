use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("destinations", |table| {
            table.string("last_test_status").nullable();
            table.timestamp("last_tested_at").nullable();
        })
        .await
}
