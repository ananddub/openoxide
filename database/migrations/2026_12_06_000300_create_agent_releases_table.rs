use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agent_releases", |table| {
            table.id();
            table.string("version");
            table.string("arch");
            table.string("sha256");
            table.big_integer("size");
            table.string("storage_path");
            table.string("disk").default("local");
            table.string("channel").default("stable");
            table.timestamps();

            table.unique(["version", "arch"]);
        })
        .await
}
