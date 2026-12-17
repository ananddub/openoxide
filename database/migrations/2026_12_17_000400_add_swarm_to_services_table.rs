use laravel::db::Transaction;

/// `deploy_mode` itself was added by `add_deploy_mode_to_services_table`.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.text("swarm_settings").nullable();
            table.big_integer("swarm_registry_id").nullable();
            table.string("swarm_last_update_state").nullable();
            table.string("swarm_image_digest").nullable();
        })
        .await
}
