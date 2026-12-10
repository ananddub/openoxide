use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("services", |table| {
            table.string("drop_archive_path").nullable();
            table.string("drop_archive_name").nullable();
            table.big_integer("drop_archive_size").nullable();
            table.string("drop_archive_root").nullable();
            table.string("drop_build_path").nullable();
        })
        .await
}
