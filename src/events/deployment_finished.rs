use laravel::event::Event;

#[derive(Event)]
pub struct DeploymentFinished {
    pub user_id: u64,
    pub service_id: u64,
    pub service_name: String,
    pub deployment_id: u64,
    pub status: String,
    pub summary: String,
}
