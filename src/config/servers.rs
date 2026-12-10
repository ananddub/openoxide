use laravel::config::Section;

#[derive(Clone, Section)]
pub struct Servers {
    #[env("OPENOXIDE_CURRENT_HOST")]
    pub current_host: Option<String>,
    #[env("OPENOXIDE_CURRENT_HOST_PORT", default = 22)]
    pub current_host_port: i32,
    #[env("OPENOXIDE_CURRENT_HOST_USER", default = "root")]
    pub current_host_user: String,
    #[env("OPENOXIDE_CURRENT_HOST_OWNER_ID")]
    pub current_host_owner_id: Option<u64>,
    #[env("OPENOXIDE_CURRENT_HOST_KEY")]
    pub current_host_key: Option<String>,
    /// The panel's public IPv4, used for `sslip.io` domains and DNS checks on the local host.
    #[env("OPENOXIDE_PUBLIC_IP")]
    pub public_ip: Option<String>,
}

impl Servers {
    /// The configured host, ignoring blank values.
    pub fn current_host(&self) -> Option<&str> {
        self.current_host
            .as_deref()
            .map(str::trim)
            .filter(|host| !host.is_empty())
    }
}
