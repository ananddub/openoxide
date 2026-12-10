use laravel::model::model;
use laravel::time::Timestamp;

/// A published `.wasm` guest module that connected `host_runner`s load through `PushModule`.
#[model]
pub struct AgentModule {
    pub id: u64,
    pub name: String,
    pub version: String,
    pub sha256: String,
    pub size: i64,
    pub storage_path: String,
    #[default]
    pub disk: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
