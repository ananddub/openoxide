use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("projects", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("slug");
            table.text("description").nullable();
            table.timestamps();

            table.unique(["user_id", "slug"]);
        })
        .await
}
