use laravel::console::{Console, command};

use crate::services::swarm_stacks::{PanelDatabase, PanelStack};

/// Print the `openoxide-panel` Swarm stack that `install.sh --swarm` deploys.
#[command("swarm:stack")]
pub async fn stack(
    /// The panel image, pinned by digest for a release install.
    #[arg(long)]
    image: String,
    /// The domain Traefik routes to the panel.
    #[arg(long)]
    domain: Option<String>,
    /// Serve the domain over HTTPS with Let's Encrypt.
    #[arg(long)]
    https: bool,
    /// Keep SQLite on the panel volume instead of Postgres. Updates then stop the old task first.
    #[arg(long)]
    sqlite: bool,
    /// Pin Postgres to the node labelled `openoxide.role=panel-db` instead of any manager.
    #[arg(long)]
    labelled_database: bool,
    console: &mut Console,
) -> laravel::Result<u8> {
    let stack = PanelStack {
        image: &image,
        database: if sqlite {
            PanelDatabase::Sqlite
        } else {
            PanelDatabase::Postgres
        },
        domain: domain.as_deref(),
        https,
        database_node_label: labelled_database,
    };
    console.line(&stack.render());
    Ok(0)
}
