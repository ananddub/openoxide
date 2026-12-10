use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("destinations", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("provider").default("aws");
            table.string("bucket");
            table.string("region").default("us-east-1");
            table.string("endpoint").nullable();
            table.string("access_key");
            table.text("secret_access_key");
            table.timestamps();

            table.unique(["user_id", "name"]);
        })
        .await
}
