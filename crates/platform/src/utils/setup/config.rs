#[derive(Clone, Debug)]
pub struct SetupPaths {
    pub base: String,
    pub traefik: String,
    pub traefik_dynamic: String,
    pub traefik_logs: String,
    pub logs: String,
    pub applications: String,
    pub compose: String,
    pub ssh: String,
    pub certificates: String,
    pub agent: String,
    pub registry: String,
    pub schedules: String,
    pub volume_backups: String,
    pub volume_backup_lock: String,
    pub patch_repos: String,
}

impl SetupPaths {
    pub fn new(base: impl Into<String>) -> Self {
        let base = base.into();
        let traefik = format!("{base}/traefik");
        let traefik_dynamic = format!("{traefik}/dynamic");
        Self {
            logs: format!("{base}/logs"),
            traefik_logs: format!("{traefik}/logs"),
            applications: format!("{base}/applications"),
            compose: format!("{base}/compose"),
            ssh: format!("{base}/ssh"),
            certificates: format!("{traefik_dynamic}/certificates"),
            agent: format!("{base}/agent"),
            registry: format!("{base}/registry"),
            schedules: format!("{base}/schedules"),
            volume_backups: format!("{base}/volume-backups"),
            volume_backup_lock: format!("{base}/volume-backup-lock"),
            patch_repos: format!("{base}/patch-repos"),
            base,
            traefik,
            traefik_dynamic,
        }
    }
    pub fn all(&self) -> [&str; 15] {
        [
            &self.base,
            &self.traefik,
            &self.traefik_dynamic,
            &self.traefik_logs,
            &self.logs,
            &self.applications,
            &self.compose,
            &self.ssh,
            &self.certificates,
            &self.agent,
            &self.registry,
            &self.schedules,
            &self.volume_backups,
            &self.volume_backup_lock,
            &self.patch_repos,
        ]
    }
}

#[derive(Clone, Debug)]
pub struct SetupConfig {
    /// Build servers only need Docker and build tooling; they must not run
    /// Swarm, Traefik, or the monitoring agent setup.
    pub build_server: bool,
    /// The gRPC host's toolbox supplies rclone, so it is not installed on the host OS.
    pub toolbox: bool,
    pub paths: SetupPaths,
    pub network_name: String,
    pub traefik_name: String,
    pub traefik_version: String,
    pub http_port: u16,
    pub https_port: u16,
    pub http3_port: u16,
    pub dashboard_port: u16,
    pub acme_email: String,
    pub advertise_addr: Option<String>,
    pub agent_server_id: Option<i64>,
    pub agent_panel_url: Option<String>,
    pub agent_token: Option<String>,
    pub agent_retention_days: i64,
    /// Per-server mTLS material for the agent (PEM). When set, setup writes
    /// these to the remote host and points the agent's TLS env at them so the
    /// panel↔agent gRPC link is mutually authenticated with this server's own
    /// isolated CA.
    pub agent_mtls_ca_cert: Option<String>,
    pub agent_mtls_cert: Option<String>,
    pub agent_mtls_key: Option<String>,
}

impl Default for SetupConfig {
    fn default() -> Self {
        Self {
            build_server: false,
            toolbox: false,
            paths: SetupPaths::new(crate::utils::paths::openoxide_paths().base),
            network_name: "openoxide-network".into(),
            traefik_name: "openoxide-traefik".into(),
            traefik_version: "3.6.7".into(),
            http_port: 80,
            https_port: 443,
            http3_port: 443,
            dashboard_port: 8080,
            acme_email: "admin@localhost".into(),
            advertise_addr: None,
            agent_server_id: None,
            agent_panel_url: None,
            agent_token: None,
            agent_retention_days: 7,
            agent_mtls_ca_cert: None,
            agent_mtls_cert: None,
            agent_mtls_key: None,
        }
    }
}

#[cfg(test)]
#[path = "config_test.rs"]
mod tests;
