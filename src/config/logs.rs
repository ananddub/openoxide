use laravel::config::Section;

/// Where deployment, setup, command, schedule and backup logs live as files; the database keeps
/// only each file's path.
#[derive(Clone, Section)]
pub struct Logs {
    #[env("OPENOXIDE_LOG_DIR", default = "storage/app/logs")]
    pub dir: String,
}
