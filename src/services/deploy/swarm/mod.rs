//! Docker Swarm deploys: typed settings, stack-file rendering and rollout convergence.

pub mod converge;
pub mod distribute;
pub mod execute;
pub mod render;
pub mod rollout;
pub mod settings;

pub use converge::{
    Observation, Tracker, UpdateState, failure_message, latest_task_failure, phase_timeout_ms, update_timeout_ms,
};
pub use render::{Mount, RenderInput, Rendered, SecretRef, pinned_image, render, stack_name};
pub use settings::{Context, SettingsError, SwarmSettings};
