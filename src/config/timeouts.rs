use std::time::Duration;

use laravel::config::Section;

#[derive(Clone, Section)]
pub struct Timeouts {
    /// How long a deployment may run before it is failed and its rollout undone.
    #[env("DEPLOY_JOB_TIMEOUT_SECS", default = 1800)]
    pub deploy_secs: u32,

    /// How long putting the previous container back may take.
    #[env("DEPLOY_RESTORE_TIMEOUT_SECS", default = 60)]
    pub restore_secs: u32,

    #[env("SSH_SETUP_TIMEOUT_SECS", default = 240)]
    pub ssh_setup_secs: u32,

    #[env("AGENT_INSTALL_TIMEOUT_SECS", default = 300)]
    pub agent_install_secs: u32,
}

impl Timeouts {
    pub fn deploy(&self) -> Duration {
        seconds(self.deploy_secs)
    }

    pub fn restore(&self) -> Duration {
        seconds(self.restore_secs)
    }

    pub fn ssh_setup(&self) -> Duration {
        seconds(self.ssh_setup_secs)
    }

    pub fn agent_install(&self) -> Duration {
        seconds(self.agent_install_secs)
    }

    /// The queue's hard limit, which leaves a deployment past its own deadline time to restore.
    pub fn deploy_job(&self) -> Duration {
        self.deploy() + self.restore() + Duration::from_secs(120)
    }

    /// Both bounded phases, plus an agent rollback, the agent connecting, the Swarm bootstrap and the Traefik setup.
    pub fn setup_job(&self) -> Duration {
        self.ssh_setup() + self.agent_install() + Duration::from_secs(390)
    }

    /// One command may take as long as the whole deployment, and never less than 30 minutes.
    pub fn deploy_command_secs(&self) -> u32 {
        self.deploy_secs.max(1800)
    }
}

fn seconds(seconds: u32) -> Duration {
    Duration::from_secs(u64::from(seconds.max(1)))
}
