use super::types::CommandExecutor;
use tokio_util::sync::CancellationToken;

/// Interface name prefixes that indicate a VPN/overlay link: Tailscale,
/// WireGuard, ZeroTier, Netbird (`wt*`), Nebula, IPsec, PPP, and generic
/// tun/tap devices — rather than a regular LAN/public NIC.
const VPN_IFACE_PREFIXES: &[&str] = &["tailscale", "wg", "zt", "wt", "nebula", "ipsec", "ppp", "tun", "tap"];

fn is_vpn_iface(name: &str) -> bool {
    VPN_IFACE_PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// Shared CGNAT range (100.64.0.0/10) that Tailscale and Netbird both default
/// to for their mesh addresses, regardless of what the interface is named.
fn is_cgnat_addr(ip: &str) -> bool {
    let mut octets = ip.split('.');
    let a = octets.next().and_then(|s| s.parse::<u16>().ok());
    let b = octets.next().and_then(|s| s.parse::<u16>().ok());
    matches!((a, b), (Some(100), Some(b)) if (64..=127).contains(&b))
}

struct IfaceAddr<'a> {
    iface: &'a str,
    ip: &'a str,
}

/// Parses `ip -4 -o addr show` output into (interface, address) pairs.
fn parse_addrs(ip_addr_show_output: &str) -> impl Iterator<Item = IfaceAddr<'_>> {
    ip_addr_show_output.lines().filter_map(|line| {
        let mut fields = line.split_whitespace();
        fields.next()?; // index, e.g. "3:"
        let iface = fields.next()?;
        fields.next()?; // "inet"
        let cidr = fields.next()?;
        let ip = cidr.split('/').next()?;
        (!ip.is_empty()).then_some(IfaceAddr { iface, ip })
    })
}

/// Best-effort VPN/overlay address lookup: first by known interface naming
/// conventions, then by the shared CGNAT range used when the interface was
/// renamed or belongs to a tool we don't recognize by name.
fn first_vpn_addr(ip_addr_show_output: &str) -> Option<String> {
    let addrs: Vec<_> = parse_addrs(ip_addr_show_output).collect();
    addrs
        .iter()
        .find(|a| is_vpn_iface(a.iface))
        .or_else(|| addrs.iter().find(|a| is_cgnat_addr(a.ip)))
        .map(|a| a.ip.to_string())
}

fn first_non_loopback(hostname_dash_i_output: &str) -> Option<String> {
    hostname_dash_i_output
        .split_whitespace()
        .find(|ip| !ip.starts_with("127."))
        .map(str::to_owned)
}

/// Best-effort advertise-address detection: prefers a VPN/overlay interface
/// (by name, or by CGNAT range as a fallback signal) over the first
/// `hostname -I` entry, since the latter is usually the LAN/public NIC and
/// unreachable from peers that only share a VPN mesh. Callers can always
/// override this via an explicit `advertise_addr` setting.
pub async fn detect_advertise_addr(executor: &CommandExecutor) -> String {
    if let Ok(out) = crate::OsCli::new(executor).network().ipv4_addresses().run().await
        && let Some(ip) = first_vpn_addr(&out.stdout)
    {
        return ip;
    }
    crate::OsCli::new(executor)
        .system()
        .host_addresses()
        .run()
        .await
        .ok()
        .and_then(|out| first_non_loopback(&out.stdout))
        .unwrap_or_else(|| "127.0.0.1".into())
}

pub async fn detect_advertise_addr_cancelled(executor: &CommandExecutor, cancel: &CancellationToken) -> String {
    let os = crate::OsCli::new(executor);
    if let Ok(out) = os.network().ipv4_addresses().run_cancelled(cancel).await
        && let Some(ip) = first_vpn_addr(&out.stdout)
    {
        return ip;
    }
    os.system()
        .host_addresses()
        .run_cancelled(cancel)
        .await
        .ok()
        .and_then(|out| first_non_loopback(&out.stdout))
        .unwrap_or_else(|| "127.0.0.1".into())
}

#[cfg(test)]
#[path = "advertise_addr_test.rs"]
mod tests;
