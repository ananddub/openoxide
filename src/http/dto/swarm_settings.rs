use serde::Serialize;

use crate::services::deploy::swarm::SwarmSettings;
use crate::services::deploy::swarm::rollout::Task;

/// The sections `PATCH /services/{service}/swarm/{section}` can replace, as named in `SwarmSettings`.
pub const SECTIONS: [&str; 13] = [
    "mode",
    "placement",
    "update_config",
    "rollback_config",
    "restart_policy",
    "healthcheck",
    "labels",
    "networks",
    "stop_grace_period",
    "endpoint_spec",
    "log_driver",
    "ulimits",
    "resources",
];

#[derive(Serialize)]
pub struct SwarmSettingsView {
    pub deploy_mode: String,
    pub settings: SwarmSettings,
    pub replicas: i32,
    pub registry_id: Option<u64>,
    pub last_update_state: Option<String>,
    pub image_digest: Option<String>,
    /// Facts the form cannot know: why a section may not apply to this service.
    pub notices: Vec<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ScaleService {
    #[validate(required)]
    pub replicas: u64,
}

#[derive(Serialize)]
pub struct SwarmTaskView {
    #[serde(flatten)]
    pub task: Task,
    /// The panel server the node is registered as, which a shell or its logs go through.
    pub server_id: Option<u64>,
}
