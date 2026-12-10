use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            table.string("agent_held_version").nullable();
        })
        .await
}
