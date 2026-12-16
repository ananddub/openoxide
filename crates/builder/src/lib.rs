//! Builds and deploys applications and Compose projects on a host.
//!
//! [`utils::builder`] holds the deployment builders; the host application supplies their data
//! through the traits in [`utils::builder::repository`]. [`Build`] is the smaller
//! image-only planner.

pub mod utils;

mod lines;
mod plan;

pub use lines::LineSplitter;

pub use plan::{Build, BuildStrategy, Command, Plan, PlanError, Tool};
pub use utils::builder::application::adapter;
