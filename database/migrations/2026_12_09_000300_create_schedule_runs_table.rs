use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("schedule_runs", |table| {
            table.id();
            table.foreign_id("schedule_id").constrained().cascade_on_delete();
            table.string("run_id");
            table.string("status");
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.integer("exit_code").nullable();
            table.text("output").nullable();
            table.timestamps();

            table.unique(["run_id"]);
            table.index(["schedule_id"]);
        })
        .await
}
