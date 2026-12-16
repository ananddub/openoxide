use crate::exec::CommandExecutor;
use crate::exec::script::IntoCommand;

pub mod command;
pub mod exists;
pub mod usage;

pub use command::SystemCommandBuilder;
pub use exists::CommandExistsBuilder;

pub struct SystemCli<'a> {
    pub(crate) executor: &'a CommandExecutor,
}

impl<'a> SystemCli<'a> {
    pub fn info(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "uname", vec!["-a".to_string()])
    }
    pub fn hostname(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "hostname", vec![])
    }
    pub fn host_addresses(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "hostname", vec!["-I".into()])
    }
    pub fn set_hostname(&self, name: impl IntoCommand) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "hostname", vec![name.build_str()])
    }
    pub fn kernel(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "uname", vec!["-r".to_string()])
    }
    pub fn arch(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "uname", vec!["-m".to_string()])
    }
    pub fn distribution(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "cat", vec!["/etc/os-release".to_string()])
    }
    pub fn uptime(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "uptime", vec!["-p".to_string()])
    }
    pub fn shell(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "printenv", vec!["SHELL".into()])
    }
    pub fn which(&self, bin: impl IntoCommand) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "which", vec![bin.build_str()])
    }
    pub fn tool_version(&self, bin: impl IntoCommand) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, &bin.build_str(), vec!["--version".into()])
    }
    pub fn current_groups(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "groups", vec![])
    }
    /// Appends `group` to the user's supplementary groups; it applies from their next login.
    pub fn add_user_to_group(&self, user: impl IntoCommand, group: impl IntoCommand) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(
            self.executor,
            "usermod",
            vec!["-aG".into(), group.build_str(), user.build_str()],
        )
    }
    pub fn has_command(&self, bin: impl IntoCommand) -> CommandExistsBuilder<'a> {
        CommandExistsBuilder::new(self.executor, bin)
    }
    pub fn timezone(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(
            self.executor,
            "timedatectl",
            vec!["show".to_string(), "--property=Timezone".to_string()],
        )
    }
    pub fn set_timezone(&self, tz: impl IntoCommand) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(
            self.executor,
            "timedatectl",
            vec!["set-timezone".to_string(), tz.build_str()],
        )
    }
    pub fn reboot(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "reboot", vec![])
    }
    pub fn shutdown(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "shutdown", vec!["-h".to_string(), "now".to_string()])
    }
    pub fn cpu_count(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "nproc", vec![])
    }
    pub fn total_memory(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(
            self.executor,
            "awk",
            vec!["/MemTotal:/ { print $2 * 1024 }".into(), "/proc/meminfo".into()],
        )
    }
    pub fn free_memory(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(
            self.executor,
            "awk",
            vec!["/MemAvailable:/ { print $2 * 1024 }".into(), "/proc/meminfo".into()],
        )
    }
    /// The raw `/proc/stat`; `usage::parse_cpu_times` reads it.
    pub fn cpu_times(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "cat", vec!["/proc/stat".to_string()])
    }
    /// The raw `/proc/meminfo`; `usage::parse_meminfo` reads it.
    pub fn meminfo(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "cat", vec!["/proc/meminfo".to_string()])
    }
    /// The raw `/proc/loadavg`; `usage::parse_loadavg` reads it.
    pub fn loadavg(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "cat", vec!["/proc/loadavg".to_string()])
    }
    /// The raw `/proc/uptime`; `usage::parse_proc_uptime` reads it.
    pub fn proc_uptime(&self) -> SystemCommandBuilder<'a> {
        SystemCommandBuilder::new(self.executor, "cat", vec!["/proc/uptime".to_string()])
    }
}
