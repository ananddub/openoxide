use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.big_integer("environment_id").nullable();
            table.text("description").nullable();
            table.string("cpu_limit").nullable();
            table.string("memory_limit").nullable();
            table.string("compose_type").nullable();
            table.string("db_kind").nullable();
            table.string("db_name").nullable();
            table.string("db_user").nullable();
            table.text("db_password_encrypted").nullable();
            table.big_integer("git_provider_id").nullable();
            table.big_integer("registry_id").nullable();
            table.string("build_command").nullable();
            table.string("start_command").nullable();
            table.boolean("auto_deploy").default(false);
        })
        .await
}
