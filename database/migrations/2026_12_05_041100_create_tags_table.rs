use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tags", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("color").default("#3b82f6");
            table.text("description").nullable();
            table.timestamps();

            table.unique(["user_id", "name"]);
        })
        .await
}
