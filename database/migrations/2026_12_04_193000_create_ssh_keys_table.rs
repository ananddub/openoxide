use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("ssh_keys", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("name");
            table.text("public_key");
            table.long_text("private_key_encrypted");
            table.string("fingerprint").nullable();
            table.timestamps();

            table.index(["user_id"]);
        })
        .await
}
