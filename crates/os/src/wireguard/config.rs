#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireGuardPeer {
    pub(crate) public_key: String,
    pub(crate) allowed_ips: Vec<String>,
    pub(crate) endpoint: Option<String>,
    pub(crate) persistent_keepalive: Option<u16>,
}

pub struct WireGuardPeerBuilder {
    peer: WireGuardPeer,
}

impl WireGuardPeerBuilder {
    pub fn new(public_key: impl Into<String>) -> Self {
        Self {
            peer: WireGuardPeer {
                public_key: public_key.into(),
                allowed_ips: Vec::new(),
                endpoint: None,
                persistent_keepalive: None,
            },
        }
    }

    pub fn allowed_ip(mut self, network: impl Into<String>) -> Self {
        self.peer.allowed_ips.push(network.into());
        self
    }

    pub fn endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.peer.endpoint = Some(endpoint.into());
        self
    }

    pub fn persistent_keepalive(mut self, seconds: u16) -> Self {
        self.peer.persistent_keepalive = Some(seconds);
        self
    }

    pub fn build(self) -> Result<WireGuardPeer, WireGuardConfigError> {
        validate_key(&self.peer.public_key).map_err(|_| WireGuardConfigError::InvalidPublicKey)?;
        if self.peer.allowed_ips.is_empty() {
            return Err(WireGuardConfigError::MissingAllowedIps);
        }
        if let Some(endpoint) = &self.peer.endpoint {
            validate_endpoint(endpoint)?;
        }
        for allowed in &self.peer.allowed_ips {
            let network = allowed
                .parse::<ipnet::IpNet>()
                .map_err(|_| WireGuardConfigError::InvalidAllowedIp(allowed.clone()))?;
            if network.prefix_len() == 0 {
                return Err(WireGuardConfigError::DefaultRouteNotAllowed);
            }
        }
        Ok(self.peer)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WireGuardConfig {
    pub(crate) private_key: String,
    pub(crate) addresses: Vec<String>,
    pub(crate) listen_port: Option<u16>,
    pub(crate) dns: Vec<std::net::IpAddr>,
    pub(crate) mtu: Option<u16>,
    pub(crate) table: Option<WireGuardRoutingTable>,
    pub(crate) pre_up: Vec<WireGuardHook>,
    pub(crate) post_up: Vec<WireGuardHook>,
    pub(crate) pre_down: Vec<WireGuardHook>,
    pub(crate) post_down: Vec<WireGuardHook>,
    pub(crate) save_config: bool,
    pub(crate) peers: Vec<WireGuardPeer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireGuardRoutingTable {
    Auto,
    Off,
    Id(u32),
}

impl std::fmt::Display for WireGuardRoutingTable {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Auto => formatter.write_str("auto"),
            Self::Off => formatter.write_str("off"),
            Self::Id(value) => write!(formatter, "{value}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireGuardHook {
    program: String,
    args: Vec<String>,
}

impl WireGuardHook {
    pub fn new(program: impl Into<String>) -> Result<Self, WireGuardConfigError> {
        let program = program.into();
        validate_hook_token(&program)?;
        Ok(Self {
            program,
            args: Vec::new(),
        })
    }

    pub fn arg(mut self, value: impl Into<String>) -> Result<Self, WireGuardConfigError> {
        let value = value.into();
        validate_hook_token(&value)?;
        self.args.push(value);
        Ok(self)
    }

    fn render(&self) -> String {
        std::iter::once(&self.program)
            .chain(self.args.iter())
            .map(|value| crate::exec::script::shell_single_quote(value))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub struct WireGuardConfigBuilder {
    config: WireGuardConfig,
}

impl WireGuardConfigBuilder {
    pub fn new(private_key: impl Into<String>) -> Self {
        Self {
            config: WireGuardConfig {
                private_key: private_key.into(),
                ..Default::default()
            },
        }
    }

    pub fn address(mut self, address: impl Into<String>) -> Self {
        self.config.addresses.push(address.into());
        self
    }

    pub fn listen_port(mut self, port: u16) -> Self {
        self.config.listen_port = Some(port);
        self
    }

    pub fn dns(mut self, server: std::net::IpAddr) -> Self {
        self.config.dns.push(server);
        self
    }

    pub fn mtu(mut self, mtu: u16) -> Self {
        self.config.mtu = Some(mtu);
        self
    }

    pub fn table(mut self, table: WireGuardRoutingTable) -> Self {
        self.config.table = Some(table);
        self
    }

    pub fn pre_up(mut self, hook: WireGuardHook) -> Self {
        self.config.pre_up.push(hook);
        self
    }

    pub fn post_up(mut self, hook: WireGuardHook) -> Self {
        self.config.post_up.push(hook);
        self
    }

    pub fn pre_down(mut self, hook: WireGuardHook) -> Self {
        self.config.pre_down.push(hook);
        self
    }

    pub fn post_down(mut self, hook: WireGuardHook) -> Self {
        self.config.post_down.push(hook);
        self
    }

    pub fn save_config(mut self, enabled: bool) -> Self {
        self.config.save_config = enabled;
        self
    }

    pub fn peer(mut self, peer: WireGuardPeer) -> Self {
        self.config.peers.push(peer);
        self
    }

    pub fn build(self) -> Result<WireGuardConfig, WireGuardConfigError> {
        self.config.validate()?;
        Ok(self.config)
    }
}

impl WireGuardConfig {
    pub fn validate(&self) -> Result<(), WireGuardConfigError> {
        validate_key(&self.private_key).map_err(|_| WireGuardConfigError::InvalidPrivateKey)?;
        if self.addresses.is_empty() {
            return Err(WireGuardConfigError::MissingAddress);
        }
        if self.listen_port == Some(0) {
            return Err(WireGuardConfigError::InvalidListenPort);
        }
        if self.mtu == Some(0) {
            return Err(WireGuardConfigError::InvalidMtu);
        }
        let mut addresses = HashSet::new();
        for address in &self.addresses {
            let network = address
                .parse::<ipnet::IpNet>()
                .map_err(|_| WireGuardConfigError::InvalidAddress(address.clone()))?;
            if !addresses.insert(network.to_string()) {
                return Err(WireGuardConfigError::DuplicateAddress(network.to_string()));
            }
        }
        let mut routes = HashSet::new();
        let mut public_keys = HashSet::new();
        for peer in &self.peers {
            validate_key(&peer.public_key).map_err(|_| WireGuardConfigError::InvalidPublicKey)?;
            if !public_keys.insert(peer.public_key.clone()) {
                return Err(WireGuardConfigError::DuplicatePeerPublicKey);
            }
            if peer.allowed_ips.is_empty() {
                return Err(WireGuardConfigError::MissingAllowedIps);
            }
            if let Some(endpoint) = &peer.endpoint {
                validate_endpoint(endpoint)?;
            }
            for allowed in &peer.allowed_ips {
                let network = allowed
                    .parse::<ipnet::IpNet>()
                    .map_err(|_| WireGuardConfigError::InvalidAllowedIp(allowed.clone()))?;
                if network.prefix_len() == 0 {
                    return Err(WireGuardConfigError::DefaultRouteNotAllowed);
                }
                let canonical = network.trunc().to_string();
                if !routes.insert(canonical.clone()) {
                    return Err(WireGuardConfigError::DuplicateAllowedIp(canonical));
                }
            }
        }
        Ok(())
    }

    pub fn render(&self) -> String {
        let mut output = String::from("[Interface]\n");
        output.push_str(&format!("PrivateKey = {}\n", self.private_key));
        if !self.addresses.is_empty() {
            output.push_str(&format!("Address = {}\n", self.addresses.join(", ")));
        }
        if let Some(port) = self.listen_port {
            output.push_str(&format!("ListenPort = {port}\n"));
        }
        if !self.dns.is_empty() {
            output.push_str(&format!(
                "DNS = {}\n",
                self.dns.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
            ));
        }
        if let Some(mtu) = self.mtu {
            output.push_str(&format!("MTU = {mtu}\n"));
        }
        if let Some(table) = &self.table {
            output.push_str(&format!("Table = {table}\n"));
        }
        render_hooks(&mut output, "PreUp", &self.pre_up);
        render_hooks(&mut output, "PostUp", &self.post_up);
        render_hooks(&mut output, "PreDown", &self.pre_down);
        render_hooks(&mut output, "PostDown", &self.post_down);
        if self.save_config {
            output.push_str("SaveConfig = true\n");
        }
        for peer in &self.peers {
            output.push_str("\n[Peer]\n");
            output.push_str(&format!("PublicKey = {}\n", peer.public_key));
            output.push_str(&format!("AllowedIPs = {}\n", peer.allowed_ips.join(", ")));
            if let Some(endpoint) = &peer.endpoint {
                output.push_str(&format!("Endpoint = {endpoint}\n"));
            }
            if let Some(keepalive) = peer.persistent_keepalive {
                output.push_str(&format!("PersistentKeepalive = {keepalive}\n"));
            }
        }
        output
    }
}

fn render_hooks(output: &mut String, name: &str, hooks: &[WireGuardHook]) {
    for hook in hooks {
        output.push_str(&format!("{name} = {}\n", hook.render()));
    }
}

fn validate_hook_token(value: &str) -> Result<(), WireGuardConfigError> {
    if value.is_empty() || value.contains(['\n', '\r', '\0']) {
        Err(WireGuardConfigError::InvalidHook)
    } else {
        Ok(())
    }
}

pub(super) fn validate_key(value: &str) -> Result<(), ()> {
    if value.chars().any(char::is_whitespace) {
        return Err(());
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(value)
        .map_err(|_| ())?;
    (decoded.len() == 32).then_some(()).ok_or(())
}

pub(super) fn validate_endpoint(value: &str) -> Result<(), WireGuardConfigError> {
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return Err(WireGuardConfigError::InvalidEndpoint);
    }
    if value.parse::<std::net::SocketAddr>().is_ok() {
        return Ok(());
    }
    let (host, port) = value.rsplit_once(':').ok_or(WireGuardConfigError::InvalidEndpoint)?;
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('-')
        || host.ends_with('-')
        || !host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
        || port.parse::<u16>().ok().filter(|port| *port != 0).is_none()
    {
        return Err(WireGuardConfigError::InvalidEndpoint);
    }
    Ok(())
}
use std::collections::HashSet;

use base64::Engine;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WireGuardConfigError {
    #[error("invalid WireGuard private key")]
    InvalidPrivateKey,
    #[error("invalid WireGuard peer public key")]
    InvalidPublicKey,
    #[error("WireGuard interface requires at least one address")]
    MissingAddress,
    #[error("duplicate WireGuard interface address: {0}")]
    DuplicateAddress(String),
    #[error("WireGuard listen port must be greater than zero")]
    InvalidListenPort,
    #[error("WireGuard MTU cannot be zero")]
    InvalidMtu,
    #[error("invalid WireGuard hook command")]
    InvalidHook,
    #[error("invalid WireGuard address: {0}")]
    InvalidAddress(String),
    #[error("invalid WireGuard allowed IP: {0}")]
    InvalidAllowedIp(String),
    #[error("default routes are not allowed for management tunnels")]
    DefaultRouteNotAllowed,
    #[error("duplicate WireGuard allowed IP: {0}")]
    DuplicateAllowedIp(String),
    #[error("duplicate WireGuard peer public key")]
    DuplicatePeerPublicKey,
    #[error("WireGuard peer requires at least one allowed IP")]
    MissingAllowedIps,
    #[error("invalid WireGuard endpoint")]
    InvalidEndpoint,
}

#[cfg(test)]
#[path = "config_test.rs"]
mod tests;
