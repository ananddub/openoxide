use std::collections::BTreeMap;

#[laravel::query]
pub struct LeaveSwarmQuery {
    pub force: Option<bool>,
}

#[laravel::query]
pub struct RemoveNodeQuery {
    pub force: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSwarmNode {
    /// `manager` or `worker`.
    pub role: Option<String>,
    /// `active`, `pause` or `drain`.
    pub availability: Option<String>,
    /// Labels to set; placement constraints match on them.
    pub add_labels: Option<BTreeMap<String, String>>,
    pub remove_labels: Option<Vec<String>>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreSwarmJoin {
    /// The panel server whose Swarm this one joins.
    pub manager_server_id: u64,
    /// `worker` (default) or `manager`.
    pub role: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreSwarmSync {
    /// The servers whose Swarm is read again; ones that are not the user's are ignored.
    pub server_ids: Vec<u64>,
}
