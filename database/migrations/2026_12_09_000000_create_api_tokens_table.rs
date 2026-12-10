use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("api_tokens", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("prefix");
            table.string("token_hash");
            table.timestamp("last_used_at").nullable();
            table.timestamps();

            table.unique(["token_hash"]);
            table.index(["user_id"]);
        })
        .await
}
