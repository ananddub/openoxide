use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("certificates", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.foreign_id("server_id").nullable().constrained().null_on_delete();
            table.string("name");
            table.string("certificate_path");
            table.long_text("certificate_data");
            table.long_text("private_key_encrypted");
            table.boolean("auto_renew").default(false);
            table.timestamps();

            table.index(["user_id"]);
        })
        .await?;

    tx.schema()
        .create("certificate_renewals", |table| {
            table.id();
            table.foreign_id("certificate_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("status");
            table.text("error").nullable();
            table.timestamp("started_at");
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["certificate_id"]);
        })
        .await
}
