use laravel::model::model;
use laravel::time::Timestamp;

#[model]
pub struct AgentRelease {
    pub id: u64,
    pub version: String,
    pub arch: String,
    pub sha256: String,
    pub size: i64,
    pub storage_path: String,
    #[default]
    pub disk: String,
    #[default]
    pub channel: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
