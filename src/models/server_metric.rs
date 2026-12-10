use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Server;

#[model]
pub struct ServerMetric {
    pub id: u64,
    pub server_id: u64,
    pub cpu_percent: f64,
    pub mem_used: i64,
    pub mem_total: i64,
    pub disk_used: i64,
    pub disk_total: i64,
    pub load1: f64,
    #[default]
    pub net_rx: i64,
    #[default]
    pub net_tx: i64,
    #[default]
    pub containers_running: i32,
    pub recorded_at: Timestamp,

    #[belongs_to]
    pub server: BelongsTo<Server>,
}
