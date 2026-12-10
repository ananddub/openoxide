use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agent_modules", |table| {
            table.id();
            table.string("name");
            table.string("version");
            table.string("sha256");
            table.big_integer("size");
            table.string("storage_path");
            table.string("disk").default("local");
            table.timestamps();

            table.unique(["name", "version"]);
        })
        .await
}
