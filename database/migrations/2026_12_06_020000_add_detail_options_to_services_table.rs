use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.string("source_type").nullable();
            table.string("build_type").nullable();
            table.string("build_path").nullable();
            table.string("docker_context_path").nullable();
            table.string("docker_build_stage").nullable();
            table.string("railpack_version").nullable();
            table.string("heroku_version").nullable();
            table.string("publish_directory").nullable();
            table.boolean("is_static_spa").default(false);
            table.string("command_args").nullable();
            table.string("watch_paths").nullable();
            table.boolean("enable_submodules").default(false);
            table.string("cpu_reservation").nullable();
            table.string("memory_reservation").nullable();
            table.integer("replicas").default(1);
            table.integer("external_port").nullable();
            table.boolean("randomize_names").default(false);
            table.string("randomize_suffix").nullable();
            table.text("custom_networks").nullable();
            table.boolean("detach_default_network").default(false);
            table.string("healthcheck_path").nullable();
            table.integer("healthcheck_interval").default(30);
            table.integer("healthcheck_timeout").default(10);
            table.integer("healthcheck_retries").default(3);
            table.text("postgres_config").nullable();
            table.text("webhook_token_encrypted").nullable();
        })
        .await
}
