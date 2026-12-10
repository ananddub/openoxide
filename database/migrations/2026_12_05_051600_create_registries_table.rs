use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("registries", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.big_integer("server_id").nullable();
            table.string("name");
            table.string("registry_url");
            table.string("username");
            table.text("password");
            table.string("last_test_status").nullable();
            table.timestamp("last_tested_at").nullable();
            table.timestamps();

            table.unique(["user_id", "name"]);
        })
        .await
}
