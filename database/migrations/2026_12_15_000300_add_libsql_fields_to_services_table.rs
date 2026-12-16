use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.string("sqld_node").default("standalone");
            table.string("sqld_primary_url").nullable();
            table.boolean("enable_namespaces").default(false);
            table.integer("external_grpc_port").nullable();
            table.integer("external_admin_port").nullable();
        })
        .await
}
