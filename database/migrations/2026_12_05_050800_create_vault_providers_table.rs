use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("vault_providers", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("provider_type").default("HASHICORP");
            table.string("api_url").nullable();
            table.text("auth_token");
            table.string("namespace").nullable();
            table.text("config_json").nullable();
            table.string("last_test_status").nullable();
            table.timestamp("last_tested_at").nullable();
            table.timestamps();

            table.unique(["user_id", "name"]);
        })
        .await
}
