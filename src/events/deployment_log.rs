use laravel::event::Event;

/// New deployment log text, `offset` bytes into the log, for whoever is watching it.
#[derive(Event)]
#[event(broadcast(name = "deployment.log", private = "user.{user_id}", immediately))]
pub struct DeploymentLogAppended {
    pub user_id: u64,
    pub deployment_id: u64,
    pub offset: usize,
    pub text: String,
}
