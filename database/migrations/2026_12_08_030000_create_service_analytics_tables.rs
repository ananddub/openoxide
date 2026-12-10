use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("service_traffic_buckets", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            // Unix seconds at the start of the minute.
            table.big_integer("bucket");
            table.big_integer("requests");
            table.big_integer("status_2xx");
            table.big_integer("status_3xx");
            table.big_integer("status_4xx");
            table.big_integer("status_5xx");
            table.big_integer("bytes_sent");
            table.big_integer("total_duration_ms");

            table.unique(["service_id", "bucket"]);
            table.index(["bucket"]);
        })
        .await?;
    tx.schema()
        .create("service_traffic_breakdowns", |table| {
            table.id();
            table.foreign_id("service_id").constrained().cascade_on_delete();
            // Unix seconds at the start of the five-minute window.
            table.big_integer("bucket");
            table.string("dimension");
            table.string("value");
            table.big_integer("requests");
            table.big_integer("bytes_sent");

            table.unique(["service_id", "dimension", "bucket", "value"]);
            table.index(["bucket"]);
        })
        .await?;
    tx.schema()
        .create("access_log_cursors", |table| {
            table.id();
            table.foreign_id("server_id").constrained().cascade_on_delete();
            table.string("path");
            table.big_integer("position");
            table.big_integer("anchor_length");
            table.string("anchor_hash");

            table.unique(["server_id", "path"]);
        })
        .await
}
