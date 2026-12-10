use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.string("restart_policy").nullable();
            table.integer("stop_grace_period").nullable();
            table.string("log_driver").nullable();
            table.text("container_labels").nullable();
            table.string("healthcheck_command").nullable();
            table.boolean("pull_images").default(false);
        })
        .await?;

    tx.schema()
        .create("service_securities", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            table.string("username");
            table.string("password_hash");
            table.timestamps();

            table.unique(["service_id", "username"]);
        })
        .await
}
