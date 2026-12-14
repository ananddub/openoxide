use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("service_backups", |table| {
            table.string("file_name").nullable();
            table.string("database_name").nullable();
            table.string("compose_service").nullable();
            table.string("db_type").nullable();
            table.string("db_user").nullable();
            table.text("db_password_encrypted").nullable();
        })
        .await?;

    tx.schema()
        .create("service_backup_runs", |table| {
            table.id();
            table.foreign_id("service_backup_id").constrained().cascade_on_delete();
            table.string("run_id");
            table.string("operation");
            table.string("status");
            table.big_integer("destination_id").nullable();
            table.string("object_key").nullable();
            table.big_integer("size_bytes").nullable();
            table.string("volume_name").nullable();
            table.string("database_name").nullable();
            table.boolean("pruned").default(false);
            table.text("output").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["service_backup_id"]);
        })
        .await
}
