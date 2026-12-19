use laravel::db::Transaction;

macro_rules! claim {
    ($tx:expr, $($table:literal),+) => {$(
        $tx.query(concat!(
            "UPDATE ", $table, " SET workspace_id = (SELECT workspaces.id FROM workspaces \
             WHERE workspaces.owner_id = ", $table, ".user_id AND workspaces.is_personal = TRUE) \
             WHERE workspace_id IS NULL AND user_id IS NOT NULL"
        ))
        .statement()
        .await?;
    )+};
}

/// Every existing user gets a personal workspace holding what they already own, so nothing disappears.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "INSERT INTO workspaces (name, slug, owner_id, is_personal, created_at, updated_at) \
         SELECT users.name || '''s workspace', 'personal-' || CAST(users.id AS VARCHAR(20)), users.id, TRUE, \
                users.created_at, users.created_at \
         FROM users \
         WHERE NOT EXISTS (SELECT 1 FROM workspaces WHERE workspaces.owner_id = users.id AND workspaces.is_personal = TRUE)",
    )
    .statement()
    .await?;

    tx.query(
        "INSERT INTO workspace_members (workspace_id, user_id, role, created_at, updated_at) \
         SELECT workspaces.id, workspaces.owner_id, 'owner', workspaces.created_at, workspaces.created_at \
         FROM workspaces \
         WHERE NOT EXISTS (SELECT 1 FROM workspace_members \
                           WHERE workspace_members.workspace_id = workspaces.id \
                           AND workspace_members.user_id = workspaces.owner_id)",
    )
    .statement()
    .await?;

    tx.query(
        "UPDATE users SET active_workspace_id = (SELECT workspaces.id FROM workspaces \
         WHERE workspaces.owner_id = users.id AND workspaces.is_personal = TRUE) \
         WHERE active_workspace_id IS NULL",
    )
    .statement()
    .await?;

    claim!(
        tx,
        "projects",
        "servers",
        "ssh_keys",
        "git_providers",
        "registries",
        "destinations",
        "certificates",
        "notification_channels",
        "vault_providers",
        "audit_logs",
        "schedules",
        "api_tokens",
        "tags",
        "mail_providers",
        "dns_providers"
    );

    Ok(())
}
