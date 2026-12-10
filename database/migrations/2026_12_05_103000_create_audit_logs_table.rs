use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_logs", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.string("user_email");
            table.string("action");
            table.string("category").default("settings");
            table.string("resource_type");
            table.string("resource_name").nullable();
            table.string("ip_address").nullable();
            table.text("metadata").nullable();
            table.timestamps();
        })
        .await
}
