use laravel::auth::policy;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use os::docker::handles::containers::ShellKind;
use serde::{Deserialize, Serialize};

use crate::models::{Server, Service, User, can_use};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl ScheduleStatus {
    pub const ACTIVE: [Self; 2] = [Self::Queued, Self::Running];
}

/// Where a schedule runs, as in Dokploy: inside a service's container, on the panel host, or on
/// one remote server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleScope {
    Service,
    Panel,
    Server,
}

/// The shell a command run inside a container is interpreted by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleShell {
    #[default]
    Sh,
    Bash,
}

impl From<ScheduleShell> for ShellKind {
    fn from(shell: ScheduleShell) -> Self {
        match shell {
            ScheduleShell::Sh => Self::Sh,
            ScheduleShell::Bash => Self::Bash,
        }
    }
}

#[model]
pub struct Schedule {
    pub id: u64,
    pub user_id: u64,
    pub workspace_id: Option<u64>,
    pub service_id: Option<u64>,
    #[default]
    pub scope: ScheduleScope,
    pub server_id: Option<u64>,
    pub name: String,
    pub description: Option<String>,
    pub cron_expression: String,
    /// IANA zone the cron expression is read in. `None` is UTC.
    pub timezone: Option<String>,
    pub command: String,
    /// The shell script a panel or server schedule runs; service schedules run `command`.
    pub script: Option<String>,
    /// The container the command runs inside: a compose service of the stack, or the service's
    /// own container. `None` runs on the server itself.
    pub service_name: Option<String>,
    /// Swarm services only: run in every replica, on every node, instead of the first running task.
    #[default]
    pub all_replicas: bool,
    /// Only used when `service_name` targets a container.
    #[default]
    pub shell_type: ScheduleShell,
    #[default]
    pub enabled: bool,
    pub last_status: Option<ScheduleStatus>,
    pub last_output: Option<String>,
    pub last_run_at: Option<Timestamp>,
    /// Fences a run: only the job holding the current id may claim or record it.
    #[serde(skip)]
    pub run_id: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub service: BelongsTo<Option<Service>>,
    #[belongs_to]
    pub server: BelongsTo<Option<Server>>,
}

pub struct SchedulePolicy;

#[policy]
impl SchedulePolicy {
    pub fn view(user: &User, schedule: &Schedule) -> bool {
        can_use(user, schedule.user_id, schedule.workspace_id)
    }

    pub fn update(user: &User, schedule: &Schedule) -> bool {
        can_use(user, schedule.user_id, schedule.workspace_id)
    }

    pub fn delete(user: &User, schedule: &Schedule) -> bool {
        can_use(user, schedule.user_id, schedule.workspace_id)
    }
}
