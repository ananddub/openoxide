use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("schedules", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table
                .foreign_id("service_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.string("name");
            table.string("cron_expression");
            table.text("command");
            table.boolean("enabled").default(true);
            table.string("last_status").nullable();
            table.text("last_output").nullable();
            table.timestamp("last_run_at").nullable();
            table.timestamps();
            table.unique(["user_id", "name"]);
        })
        .await
}
