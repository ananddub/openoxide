use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notification_channels", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table.string("name");
            table.string("kind");
            table.string("summary");
            table.text("config_encrypted");
            table.boolean("is_default").default(false);
            table.string("last_test_status").nullable();
            table.timestamp("last_tested_at").nullable();
            table.timestamps();
            table.unique(["user_id", "name"]);
        })
        .await
}
