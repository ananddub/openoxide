use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("certificates", |table| {
            table.string("source").default("custom");
            table.text("domains").nullable();
            table.timestamp("expires_at").nullable();
            table.string("install_status").nullable();
            table.text("install_error").nullable();
            table.timestamp("installed_at").nullable();
            table.big_integer("installed_server_id").nullable();
        })
        .await
}
