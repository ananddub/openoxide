use laravel::event::Event;

use crate::services::containers::LiveContainer;

#[derive(Event)]
#[event(broadcast(name = "agent.status", private = "servers.{server_id}", immediately))]
pub struct AgentStatusChanged {
    pub server_id: u64,
    #[event(skip)]
    pub user_id: u64,
    pub status: String,
    pub version: Option<String>,
}

#[derive(Event)]
#[event(broadcast(name = "agent.metrics", private = "servers.{server_id}", immediately))]
pub struct ServerMetricsUpdated {
    pub server_id: u64,
    pub cpu_percent: f64,
    pub mem_used: u64,
    pub mem_total: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    pub load1: f64,
    pub containers_running: u32,
    pub recorded_at: String,
}

#[derive(Event)]
#[event(broadcast(name = "containers.sampled", private = "servers.{server_id}", immediately))]
pub struct ContainersSampled {
    pub server_id: u64,
    pub sequence: u64,
    pub part: usize,
    pub parts: usize,
    pub containers: Vec<LiveContainer>,
}

#[derive(Event)]
pub struct AgentStale {
    pub server_id: u64,
    pub user_id: u64,
    pub server_name: String,
    pub reason: String,
}

#[derive(Event)]
pub struct AgentRecovered {
    pub server_id: u64,
    pub user_id: u64,
    pub server_name: String,
}
