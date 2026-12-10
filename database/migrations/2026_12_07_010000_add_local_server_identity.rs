use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            table.boolean("is_local").nullable();
            table.unique(["user_id", "is_local"]);
        })
        .await?;

    tx.schema()
        .alter("ssh_keys", |table| {
            table.boolean("is_local").nullable();
            table.unique(["user_id", "is_local"]);
        })
        .await
}
