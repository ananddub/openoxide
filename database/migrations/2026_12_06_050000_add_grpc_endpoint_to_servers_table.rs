use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            // Set for hosts the panel can dial directly (`https://10.0.0.5:50051`); hosts behind NAT
            // leave it empty and dial the panel's tunnel listener instead.
            table.string("grpc_endpoint").nullable();
            table.string("agent_protocol").default("ws");
        })
        .await
}
