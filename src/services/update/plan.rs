//! What the panel hands the updater: the signed manifest and how this installation is laid out.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Plan {
    /// Verified again by the updater, so a tampered plan cannot name another artifact.
    pub token: String,
    pub target: Target,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Target {
    Binary {
        install: PathBuf,
        database: PathBuf,
        health_url: String,
    },
    Docker {
        compose_files: Vec<String>,
        project: String,
        env_file: PathBuf,
        database: PathBuf,
        current_image: String,
    },
    /// The panel runs as the `openoxide-panel` Swarm stack; no `database` means Postgres.
    Swarm {
        database: Option<PathBuf>,
        current_image: String,
    },
}

impl Plan {
    pub fn read(run_dir: &std::path::Path) -> Result<Self, String> {
        let bytes = std::fs::read(run_dir.join("plan.json")).map_err(|e| format!("No update plan: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("Invalid update plan: {e}"))
    }

    pub fn write(&self, run_dir: &std::path::Path) -> std::io::Result<()> {
        std::fs::write(run_dir.join("plan.json"), serde_json::to_vec(self)?)
    }
}
