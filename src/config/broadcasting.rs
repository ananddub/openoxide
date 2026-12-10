use std::time::Duration;

use laravel::config::broadcasting::ConnectionConfig;
use laravel::config::{Config, Env};

/// Publish to Reverb at `REVERB_INTERNAL_URL` (the loopback address inside the container) instead
/// of `REVERB_HOST`, which is the public address browsers use and may not be reachable from the
/// server itself, and give up quickly when it is down.
pub fn use_internal_reverb(config: &mut Config, env: &Env) {
    let internal_url = env.get::<String>("REVERB_INTERNAL_URL").filter(|url| !url.is_empty());
    for connection in config.broadcasting.connections.values_mut() {
        if let ConnectionConfig::Reverb(reverb) = connection {
            if let Some(url) = &internal_url {
                reverb.endpoint.clone_from(url);
            }
            reverb.timeout = Duration::from_secs(1).into();
        }
    }
}
