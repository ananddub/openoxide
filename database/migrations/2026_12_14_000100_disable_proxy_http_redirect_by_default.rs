use laravel::db::AnyTransaction;

/// A global HTTP to HTTPS redirect breaks plain HTTP domains, and no screen ever offered it as a
/// choice, so every stored `true` is the old default. Re-adding the column resets them portably.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("servers", |table| {
            table.drop_column("proxy_http_redirect");
        })
        .await?;
    tx.schema()
        .alter("servers", |table| {
            table.boolean("proxy_http_redirect").default(false);
        })
        .await
}
