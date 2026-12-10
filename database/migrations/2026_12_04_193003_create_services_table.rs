use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("services", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("server_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("kind").default("app");
            table.string("image").nullable();
            table.string("repo_url").nullable();
            table.string("branch").default("main");
            table.string("dockerfile_path").nullable();
            table.long_text("compose_yaml").nullable();
            table.integer("port").default(3000);
            table.string("domain").nullable();
            table.long_text("env_vars_encrypted").nullable();
            table.string("status").default("idle");
            table.string("container_id").nullable();
            table.timestamp("last_deployed_at").nullable();
            table.timestamps();

            table.index(["project_id", "kind", "status"]);
            table.index(["server_id"]);
        })
        .await
}
