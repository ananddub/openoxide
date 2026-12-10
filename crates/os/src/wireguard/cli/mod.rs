mod config_file;
mod key_command;
mod quick;
mod set;
mod show;
mod show_config;
mod types;

pub use config_file::WireGuardConfigFileBuilder;
pub use quick::WireGuardQuickBuilder;
pub use set::WireGuardSetBuilder;
pub use show::WireGuardShowBuilder;
pub use show_config::WireGuardShowConfigBuilder;
pub use types::{
    AllowedIpAction, AllowedIpChange, FirewallMark, WireGuardConfigAction, WireGuardPeerUpdate, WireGuardQuickAction,
    WireGuardShowField, WireGuardShowTarget,
};

use crate::exec::{ExecError, ExecResult};

pub(super) fn command_error(message: impl Into<String>) -> ExecError {
    ExecError::CommandFailed {
        code: None,
        stderr: message.into(),
    }
}

pub(super) fn validate_interface_name(name: &str) -> ExecResult<()> {
    if !name.is_empty()
        && name.len() <= 15
        && name
            .chars()
            .all(|value| value.is_ascii_alphanumeric() || matches!(value, '-' | '_' | '=' | '+'))
    {
        Ok(())
    } else {
        Err(command_error("invalid WireGuard interface name"))
    }
}

pub(super) fn validate_interface_or_config(value: &str) -> ExecResult<()> {
    if value.ends_with(".conf") {
        if value.is_empty() || value.contains(['\n', '\r', '\0']) {
            return Err(command_error("invalid WireGuard configuration path"));
        }
        Ok(())
    } else {
        validate_interface_name(value)
    }
}

pub(super) fn validate_endpoint_value(value: &str) -> ExecResult<()> {
    super::config::validate_endpoint(value).map_err(|_| command_error("invalid WireGuard endpoint"))
}

pub(super) use super::config::validate_key;
pub(super) use key_command::{WireGuardKeyAction, WireGuardKeyCommand};

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
