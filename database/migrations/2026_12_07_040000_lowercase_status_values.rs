use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "UPDATE certificate_renewals SET status = 'succeeded' WHERE status = 'SUCCEEDED'",
        "UPDATE certificate_renewals SET status = 'failed' WHERE status = 'FAILED'",
        "UPDATE schedules SET last_status = 'succeeded' WHERE last_status = 'ok'",
        "UPDATE destinations SET last_test_status = 'succeeded' WHERE last_test_status = 'ok'",
        "UPDATE vault_providers SET last_test_status = 'succeeded' WHERE last_test_status = 'ok'",
        "UPDATE registries SET last_test_status = 'succeeded' WHERE last_test_status = 'ok'",
        "UPDATE git_providers SET last_test_status = 'succeeded' WHERE last_test_status = 'ok'",
        "UPDATE mail_providers SET last_test_status = 'succeeded' WHERE last_test_status = 'ok'",
        "UPDATE notification_channels SET last_test_status = 'succeeded' WHERE last_test_status = 'ok'",
    ] {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
