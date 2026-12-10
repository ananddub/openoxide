use laravel::db::AnyTransaction;

/// Projects created before environments existed get the default one the project page used to add.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO environments (project_id, name, description, created_at, updated_at) \
         SELECT id, 'production', 'Default production environment', created_at, updated_at FROM projects \
         WHERE NOT EXISTS (SELECT 1 FROM environments WHERE environments.project_id = projects.id)",
    )
    .statement()
    .await?;

    Ok(())
}
