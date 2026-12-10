use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("schedules", |table| {
            table.string("service_name").nullable();
        })
        .await
}
