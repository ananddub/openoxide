use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("dns_providers", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("provider_type");
            table.text("config");
            table.string("last_test_status").nullable();
            table.timestamp("last_tested_at").nullable();
            table.timestamps();

            table.unique(["user_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("dns_zones", |table| {
            table.id();
            table.foreign_id("dns_provider_id").constrained().cascade_on_delete();
            table.string("zone_id");
            table.string("name");
            table.timestamp("last_synced_at").nullable();
            table.timestamps();

            table.unique(["dns_provider_id", "zone_id"]);
        })
        .await?;

    tx.schema()
        .create("dns_records", |table| {
            table.id();
            table.foreign_id("dns_zone_id").constrained().cascade_on_delete();
            table.text("provider_record_id");
            table.string("name");
            table.string("record_type");
            table.text("content");
            table.big_integer("ttl");
            table.boolean("proxied").default(false);
            table.timestamps();

            table.index(["dns_zone_id", "name"]);
        })
        .await
}
