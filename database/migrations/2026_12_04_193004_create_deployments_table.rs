use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("deployments", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            table.string("commit_sha").nullable();
            table.string("status").default("queued");
            table.long_text("logs").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["service_id", "status"]);
        })
        .await
}
