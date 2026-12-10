use laravel::config::Section;
use laravel::time::ExactDuration;

#[derive(Clone, Section)]
pub struct Agent {
    /// Public panel URL hosts and the browser reach; falls back to `APP_URL`.
    #[env("OPENOXIDE_PUBLIC_URL")]
    pub public_url: Option<String>,

    /// Disk that stores published agent binaries.
    #[env("OPENOXIDE_AGENT_DISK", default = "local")]
    pub disk: String,

    #[env("OPENOXIDE_AGENT_CHANNEL", default = "stable")]
    pub channel: String,

    /// A connected agent that stays silent this long is marked unreachable.
    #[env("OPENOXIDE_AGENT_STALE_SECONDS", seconds, default = 45)]
    pub stale_after: ExactDuration,

    /// Heartbeats are written to `last_heartbeat_at` at most this often.
    #[env("OPENOXIDE_AGENT_HEARTBEAT_WRITE_SECONDS", seconds, default = 30)]
    pub heartbeat_write_every: ExactDuration,

    /// Time after a panel boot during which stale checks stay quiet so agents can reconnect.
    #[env("OPENOXIDE_AGENT_BOOT_GRACE_SECONDS", seconds, default = 60)]
    pub boot_grace: ExactDuration,

    /// How long `RecoverAgent` waits for the agent to dial back after an SSH restart.
    #[env("OPENOXIDE_AGENT_RECOVERY_WAIT_SECONDS", seconds, default = 45)]
    pub recovery_wait: ExactDuration,

    /// `host:port` the panel listens on for dial-out `host_runner` tunnels (NAT / private VMs). Off when empty.
    #[env("OPENOXIDE_TUNNEL_LISTEN")]
    pub tunnel_listen: Option<String>,

    /// `host:port` dial-out hosts connect to when it differs from the public host + tunnel listen port.
    #[env("OPENOXIDE_TUNNEL_PUBLIC")]
    pub tunnel_public: Option<String>,

    /// Require mutual TLS on the tunnel listener and for direct gRPC dials, and provision hosts with CA-signed certs.
    #[env("OPENOXIDE_AGENT_MTLS", default = true)]
    pub mtls: bool,

    /// Directory holding the panel's root CA and identity (private keys; keep it out of backups you share).
    #[env("OPENOXIDE_AGENT_CA_DIR", default = "storage/app/agent-ca")]
    pub ca_dir: String,

    /// Enables the browser terminal as a root shell on the host (`OPENOXIDE_ALLOW_SHELL=1`).
    #[env("OPENOXIDE_AGENT_ALLOW_SHELL", default = true)]
    pub allow_shell: bool,

    /// Port browsers use for the terminal WebSocket when it is published under a different one (Docker, proxies).
    #[env("OPENOXIDE_TERMINAL_PUBLIC_PORT")]
    pub terminal_public_port: Option<u16>,

    #[env("OPENOXIDE_METRICS_RETENTION_DAYS", default = 7)]
    pub metrics_retention_days: u32,

    /// How long finished agent commands are listed.
    #[env("OPENOXIDE_COMMAND_RETENTION_DAYS", default = 7)]
    pub command_retention_days: u32,
}
