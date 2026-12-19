//! Deploys and server setups are queued jobs, not `laravel::workflow` runs. Each is one host
//! operation measured in minutes with no durable sleeps or external waits, and replaying a partly
//! finished one is unsafe, whereas workflow steps retry by default. `workflow::cancel` also lets the
//! running step finish, so `DeployService` would still need its own cancellation poll. Double
//! execution is prevented by claiming the row's `Queued` status, plus a per-server lease for setup.

pub mod agent;
pub mod analytics;
pub mod deploy_log;
pub mod deploy_service;
pub mod install_certificate;
pub mod panel_backup;
pub mod retention;
pub mod run_schedule;
pub mod service_backup;
pub mod setup_server;
pub mod swarm_operation;
pub mod sync_routes;
pub mod sync_swarm;

pub use agent::{
    CheckAgentHeartbeat, PruneAgentCommands, PruneServerMetrics, ReconcileAgentVersions, RecoverAgent, UpdateAgent,
};
pub use analytics::{PruneServiceAnalytics, SyncAccessLogs};
pub use deploy_service::DeployService;
pub use install_certificate::{InstallCertificate, RemoveCertificate};
pub use panel_backup::RunPanelBackup;
pub use retention::{
    OptimizeDatabase, PruneAuditLogs, PruneDeployments, PruneOrphanLogs, PruneQueueTables, PruneScheduleRuns,
};
pub use run_schedule::RunSchedule;
pub use service_backup::{BackupOperation, RunServiceBackup};
pub use setup_server::SetupServer;
pub use swarm_operation::{RunSwarmOperation, SwarmOperation};
pub use sync_routes::SyncRoutes;
pub use sync_swarm::SyncSwarm;
