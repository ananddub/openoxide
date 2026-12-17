use laravel::console::{Console, command};

use crate::services::swarm_stacks::PanelStack;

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
    console: &mut Console,
) -> laravel::Result<u8> {
    let stack = PanelStack {
        image: &image,
        domain: domain.as_deref(),
        https,
    };
    console.line(&stack.render());
    Ok(0)
}
