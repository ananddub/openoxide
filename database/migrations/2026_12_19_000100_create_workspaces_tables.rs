use laravel::db::Transaction;

/// Tables whose rows belong to a workspace rather than only to the user who created them.
const WORKSPACE_TABLES: [&str; 15] = [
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
    "dns_providers",
];

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("workspaces", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.foreign_id("owner_id").references("users").cascade_on_delete();
            table.boolean("is_personal").default(false);
            table.timestamps();

            table.index(["owner_id"]);
        })
        .await?;

    tx.schema()
        .create("workspace_members", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("role");
            table.timestamps();

            table.unique(["workspace_id", "user_id"]);
            table.index(["user_id"]);
        })
        .await?;

    tx.schema()
        .create("workspace_invitations", |table| {
            table.id();
            table.foreign_id("workspace_id").constrained().cascade_on_delete();
            table.string("email");
            table.string("role");
            table.string("token").unique();
            table.string("status");
            table.foreign_id("invited_by").references("users").cascade_on_delete();
            table.timestamp("expires_at");
            table.timestamps();

            table.index(["workspace_id", "status"]);
            table.index(["email"]);
        })
        .await?;

    tx.schema()
        .alter("users", |table| {
            table
                .foreign_id("active_workspace_id")
                .nullable()
                .references("workspaces")
                .null_on_delete();
        })
        .await?;

    for name in WORKSPACE_TABLES {
        tx.schema()
            .alter(name, |table| {
                table
                    .foreign_id("workspace_id")
                    .nullable()
                    .references("workspaces")
                    .null_on_delete();
                table.index(["workspace_id"]);
            })
            .await?;
    }

    Ok(())
}
