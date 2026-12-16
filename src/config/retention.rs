use laravel::config::Section;

/// How many days history is kept; `0` keeps it forever.
#[derive(Clone, Section)]
pub struct Retention {
    #[env("OPENOXIDE_AUDIT_LOG_RETENTION_DAYS", default = 90)]
    pub audit_log_days: u32,

    #[env("OPENOXIDE_DEPLOYMENT_RETENTION_DAYS", default = 90)]
    pub deployment_days: u32,

    #[env("OPENOXIDE_SCHEDULE_RUN_RETENTION_DAYS", default = 30)]
    pub schedule_run_days: u32,

    #[env("OPENOXIDE_FAILED_JOB_RETENTION_DAYS", default = 14)]
    pub failed_job_days: u32,
}
