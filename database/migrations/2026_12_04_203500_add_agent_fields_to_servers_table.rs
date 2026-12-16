use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            table.string("agent_url").nullable();
            table.text("agent_token").nullable();
            table.string("agent_version").nullable();
            table.string("transport").default("auto");
        })
        .await
}
