use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("panel_backups", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("destination_id").constrained().cascade_on_delete();
            table.string("prefix").nullable();
            table.string("cron_expression").default("0 3 * * *");
            table.integer("keep_latest").default(7);
            table.boolean("enabled").default(false);
            table.boolean("include_app_key").default(false);
            table.string("last_status").nullable();
            table.string("run_id").nullable();
            table.text("last_output").nullable();
            table.string("last_object_key").nullable();
            table.timestamp("last_run_at").nullable();
            table.timestamps();
        })
        .await
}
