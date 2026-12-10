use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("in_app_notifications", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("level");
            table.string("title");
            table.text("body");
            table.string("url").nullable();
            table.timestamp("read_at").nullable();
            table.timestamps();

            table.index(["user_id", "read_at"]);
        })
        .await
}
