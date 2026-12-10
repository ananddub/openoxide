use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("server_setups", |table| {
            table.id();
            table.foreign_id("server_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("status").default("queued");
            table.long_text("output").nullable();
            table.text("message").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["server_id", "status"]);
        })
        .await
}
