//! Dashboard updates. An updater process outside the panel drives the restart and records every
//! step in files, so progress and rollback never depend on the database being replaced.

pub mod binary;
pub mod database;
pub mod docker;
pub mod journal;
pub mod plan;
pub mod release;
pub mod runner;
pub mod swarm;

pub use journal::{AgentOutcome, AgentState, Phase, Run, Store};

use crate::config::update::Update;

/// The release this process was installed as: binary installs ship a `VERSION` file, images bake it in.
pub fn current_version() -> String {
    std::fs::read_to_string("VERSION")
        .ok()
        .map(|version| version.trim().to_string())
        .filter(|version| !version.is_empty())
        .unwrap_or_else(|| {
            option_env!("OPENOXIDE_VERSION")
                .filter(|version| !version.is_empty())
                .map_or_else(|| format!("v{}", env!("CARGO_PKG_VERSION")), str::to_string)
        })
}

pub fn store() -> Store {
    Store::new(laravel::config().section::<Update>().dir.clone())
}
