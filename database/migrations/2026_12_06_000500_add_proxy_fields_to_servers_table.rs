use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            table.string("proxy_status").default("not_installed");
            table.string("proxy_acme_email").nullable();
            table.boolean("proxy_https_enabled").default(true);
            table.boolean("proxy_http_redirect").default(true);
            table.text("proxy_config_yml").nullable();
            table.timestamp("proxy_last_checked_at").nullable();
        })
        .await
}
