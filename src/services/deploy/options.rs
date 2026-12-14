//! The Advanced tab's settings, turned into what a deployment applies.

use os::docker::core::{Memory, Mount, Port};
use os::docker::handles::RestartPolicy;

use super::plan::{ContainerPlan, DeployPlan, memory_limit, non_blank};
use crate::models::{Service, ServiceMount, ServicePort};

pub const RESTART_POLICIES: [&str; 4] = ["unless-stopped", "always", "on-failure", "no"];
pub const LOG_DRIVERS: [&str; 5] = ["json-file", "local", "journald", "syslog", "none"];

/// `docker run` settings beyond what every container gets.
#[derive(Debug, Default)]
pub struct RuntimeOptions {
    pub ports: Vec<Port>,
    pub mounts: Vec<Mount>,
    /// Host path and content, written before the container starts.
    pub files: Vec<(String, String)>,
    pub restart: Option<RestartPolicy>,
    pub stop_timeout: Option<u32>,
    pub log_driver: Option<String>,
    pub labels: Vec<(String, String)>,
    pub healthcheck: Option<Healthcheck>,
    pub memory_reservation: Option<Memory>,
    pub networks: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Healthcheck {
    pub command: String,
    pub interval: u32,
    pub timeout: u32,
    pub retries: u32,
}

/// `KEY=value` per line. The panel's own labels cannot be replaced.
pub fn parse_labels(text: &str) -> Result<Vec<(String, String)>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| match line.split_once('=') {
            Some((key, _)) if key.trim().is_empty() || key.starts_with("openoxide.") => {
                Err(format!("Label \"{line}\" has a reserved or empty name."))
            }
            Some((key, value)) => Ok((key.trim().to_string(), value.trim().to_string())),
            None => Err(format!("Label \"{line}\" must be written as name=value.")),
        })
        .collect()
}

/// Comma or newline separated Docker network names.
pub fn parse_networks(text: &str) -> Result<Vec<String>, String> {
    text.split([',', '\n'])
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| {
            let valid = name.starts_with(|c: char| c.is_ascii_alphanumeric())
                && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
            valid
                .then(|| name.to_string())
                .ok_or_else(|| format!("Invalid network name \"{name}\"."))
        })
        .collect()
}

/// A name that stays inside the directory it is written to.
pub fn is_file_name(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

/// Docker's volume name rules. Anything else could be read as a host path or a mount option.
pub fn is_volume_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
}

fn positive(value: i32, fallback: u32) -> u32 {
    u32::try_from(value).ok().filter(|v| *v > 0).unwrap_or(fallback)
}

fn runtime_options(service: &Service) -> Result<RuntimeOptions, String> {
    Ok(RuntimeOptions {
        restart: non_blank(&service.restart_policy).map(|policy| match policy {
            "always" => RestartPolicy::Always,
            // Docker's own spelling of "no retry limit".
            "on-failure" => RestartPolicy::OnFailure(0),
            "no" => RestartPolicy::No,
            _ => RestartPolicy::UnlessStopped,
        }),
        stop_timeout: service.stop_grace_period.and_then(|s| u32::try_from(s).ok()),
        log_driver: non_blank(&service.log_driver).map(str::to_string),
        labels: parse_labels(service.container_labels.as_deref().unwrap_or_default())?,
        healthcheck: non_blank(&service.healthcheck_command).map(|command| Healthcheck {
            command: command.to_string(),
            interval: positive(service.healthcheck_interval, 30),
            timeout: positive(service.healthcheck_timeout, 10),
            retries: positive(service.healthcheck_retries, 3),
        }),
        memory_reservation: memory_limit(service.memory_reservation.as_deref())?,
        networks: parse_networks(service.custom_networks.as_deref().unwrap_or_default())?,
        ..RuntimeOptions::default()
    })
}

fn publish(row: &ServicePort) -> Result<Port, String> {
    let number = |port: i32| {
        u16::try_from(port)
            .ok()
            .filter(|port| *port > 0)
            .ok_or_else(|| format!("Invalid port {port}."))
    };
    let (host, container) = (number(row.published_port)?, number(row.target_port)?);
    Ok(match row.protocol.eq_ignore_ascii_case("UDP") {
        true => Port::udp(host, container),
        false => Port::tcp(host, container),
    })
}

fn attach_mounts(container: &mut ContainerPlan, mounts: &[ServiceMount]) {
    for row in mounts {
        let (source, target) = (row.source.as_str(), row.target.as_str());
        let mount = match row.mount_type.as_str() {
            "file" => {
                let path = format!("/opt/openoxide/mounts/{}/{}", container.service_id, row.id);
                let content = row.content.clone().unwrap_or_default();
                container.options.files.push((path.clone(), content));
                match row.read_only {
                    true => Mount::bind_ro(path, target),
                    false => Mount::bind(path, target),
                }
            }
            "bind" if row.read_only => Mount::bind_ro(source, target),
            "bind" => Mount::bind(source, target),
            _ if row.read_only => Mount::volume(source, target).read_only(),
            _ => Mount::volume(source, target),
        };
        container.options.mounts.push(mount);
    }
}

/// Adds the service's Advanced settings, ports and mounts to a plan.
pub fn apply_options(
    plan: &mut DeployPlan,
    service: &Service,
    ports: &[ServicePort],
    mounts: &[ServiceMount],
) -> Result<(), String> {
    match plan {
        DeployPlan::App { container, .. } | DeployPlan::Image { container } | DeployPlan::Release { container } => {
            container.options = runtime_options(service)?;
            container.options.ports = ports.iter().map(publish).collect::<Result<_, _>>()?;
            attach_mounts(container, mounts);
        }
        DeployPlan::Database { container, .. } => {
            container.options.memory_reservation = memory_limit(service.memory_reservation.as_deref())?;
            container.options.networks = parse_networks(service.custom_networks.as_deref().unwrap_or_default())?;
            attach_mounts(container, mounts);
        }
        // A compose file declares its own ports and volumes; only config files are ours to write.
        DeployPlan::Compose(compose) => {
            for row in mounts.iter().filter(|row| row.mount_type == "file") {
                if !is_file_name(&row.source) {
                    return Err(format!("Invalid config file name \"{}\".", row.source));
                }
                let content = row.content.clone().unwrap_or_default();
                compose.files.push((row.source.clone(), content));
            }
        }
    }
    Ok(())
}
