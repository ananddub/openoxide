use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("service_domains", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            table.string("host");
            table.string("path").default("/");
            table.integer("port").default(3000);
            table.boolean("https").default(false);
            table.string("certificate_type").default("letsencrypt");
            table.boolean("strip_path").default(false);
            table.string("service_name").nullable();
            table.timestamps();

            table.index(["service_id"]);
        })
        .await?;

    tx.schema()
        .create("service_ports", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            table.integer("published_port");
            table.integer("target_port");
            table.string("protocol").default("TCP");
            table.string("publish_mode").default("HOST");
            table.timestamps();

            table.index(["service_id"]);
        })
        .await?;

    tx.schema()
        .create("service_mounts", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            table.string("mount_type").default("volume");
            table.string("source");
            table.string("target");
            table.long_text("content").nullable();
            table.boolean("read_only").default(false);
            table.timestamps();

            table.index(["service_id"]);
        })
        .await?;

    tx.schema()
        .create("service_redirects", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            table.string("regex");
            table.string("replacement");
            table.boolean("permanent").default(true);
            table.timestamps();

            table.index(["service_id"]);
        })
        .await?;

    tx.schema()
        .create("service_backups", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            table.big_integer("destination_id").nullable();
            table.string("name");
            table.string("volume_name");
            table.string("prefix").nullable();
            table.string("cron_expression").default("0 2 * * *");
            table.integer("keep_latest").default(7);
            table.boolean("enabled").default(true);
            table.string("last_status").nullable();
            table.timestamp("last_run_at").nullable();
            table.timestamps();

            table.index(["service_id"]);
        })
        .await
}
