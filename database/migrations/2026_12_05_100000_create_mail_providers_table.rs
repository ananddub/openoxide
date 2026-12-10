use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mail_providers", |table| {
            table.id();
            table
                .foreign_id("user_id")
                .constrained()
                .cascade_on_delete();
            table.string("name");
            table.string("kind").default("smtp");
            table.string("smtp_host").nullable();
            table.integer("smtp_port").default(587);
            table.string("username").nullable();
            table.text("password_encrypted").nullable();
            table.text("api_key_encrypted").nullable();
            table.string("encryption").default("starttls");
            table.string("from_address");
            table.string("from_name").nullable();
            table.string("to_addresses").nullable();
            table.boolean("is_default").default(false);
            table.string("last_test_status").nullable();
            table.timestamp("last_tested_at").nullable();
            table.timestamps();
            table.unique(["user_id", "name"]);
        })
        .await
}
