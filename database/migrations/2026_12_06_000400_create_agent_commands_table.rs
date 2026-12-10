use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agent_commands", |table| {
            table.id();
            table.foreign_id("server_id").constrained().cascade_on_delete();
            table
                .foreign_id("requested_by")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("kind");
            table.text("payload");
            table.string("status").default("pending");
            table.integer("exit_code").nullable();
            table.long_text("output").nullable();
            table.timestamp("sent_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["server_id", "status"]);
        })
        .await
}
