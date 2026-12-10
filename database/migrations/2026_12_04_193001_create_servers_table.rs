use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("servers", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("ssh_key_id").nullable().constrained().null_on_delete();
            table.string("name");
            table.string("host");
            table.integer("port").default(22);
            table.string("username").default("root");
            table.string("host_fingerprint").nullable();
            table.string("status").default("pending");
            table.string("docker_version").nullable();
            table.string("os_info").nullable();
            table.timestamp("last_checked_at").nullable();
            table.timestamps();

            table.index(["user_id", "status"]);
        })
        .await
}
