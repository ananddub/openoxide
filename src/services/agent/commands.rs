//! Typed commands stored in the `agent_commands` mailbox. Every kind resolves to one allow-listed
//! program run through `ExecTask`; the browser can never submit a raw command line.

use os::docker::DockerCli;
use os::docker::core::Port;
use os::git::GitCli;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CommandKind {
    Ping,
    DockerPs,
    DockerRun {
        image: String,
        name: String,
        #[serde(default)]
        env: Vec<(String, String)>,
        #[serde(default)]
        ports: Vec<(u16, u16)>,
        #[serde(default)]
        args: Vec<String>,
    },
    DockerStop {
        name: String,
    },
    DockerRestart {
        name: String,
    },
    DockerLogs {
        name: String,
        #[serde(default)]
        tail: Option<u32>,
    },
    GitClone {
        url: String,
        dest: String,
        #[serde(default)]
        branch: Option<String>,
    },
    GitPull {
        dir: String,
    },
    /// Allow-listed program run by panel deployments (`ServerExecutor`).
    Exec {
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        stdin: Option<String>,
    },
}

/// One program invocation: `(program, args, stdin)`.
pub type Invocation = (String, Vec<String>, Option<String>);

impl CommandKind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ping => "ping",
            Self::DockerPs => "docker_ps",
            Self::DockerRun { .. } => "docker_run",
            Self::DockerStop { .. } => "docker_stop",
            Self::DockerRestart { .. } => "docker_restart",
            Self::DockerLogs { .. } => "docker_logs",
            Self::GitClone { .. } => "git_clone",
            Self::GitPull { .. } => "git_pull",
            Self::Exec { .. } => "exec",
        }
    }

    pub fn invocation(self) -> Invocation {
        // Only the builders' argv is used here; the owning web process runs it over `ExecTask`.
        let docker = DockerCli::new_local();
        let git = GitCli::new_local();
        let containers = docker.containers();
        let words = |program: &str, args: Vec<String>| (program.to_string(), args, None);

        match self {
            Self::Ping => words("test", vec!["-d".into(), "/".into()]),
            Self::DockerPs => words(
                "docker",
                containers.ps().format("{{.Names}}\t{{.Image}}\t{{.Status}}").argv(),
            ),
            Self::DockerRun {
                image,
                name,
                env,
                ports,
                args,
            } => {
                let mut create = containers.create(image).detach().name(name).envs(env);
                for (host, container) in ports {
                    create = create.publish(Port::tcp(host, container));
                }
                words("docker", create.command(args).argv())
            }
            Self::DockerStop { name } => words("docker", containers.stop(name).argv()),
            Self::DockerRestart { name } => words("docker", containers.restart(name).argv()),
            Self::DockerLogs { name, tail } => words(
                "docker",
                containers
                    .logs(name)
                    .tail(tail.unwrap_or(200).min(5000) as usize)
                    .build_command_args(),
            ),
            Self::GitClone { url, dest, branch } => {
                let mut clone = git.clone(url).destination(dest);
                if let Some(branch) = branch {
                    clone = clone.branch(branch);
                }
                words("git", clone.end_of_options().argv())
            }
            Self::GitPull { dir } => {
                let repository = git.with_repository(dir);
                words("git", repository.arguments_for(repository.pull().argv()))
            }
            Self::Exec { program, args, stdin } => (program, args, stdin),
        }
    }
}

#[cfg(test)]
#[path = "commands_test.rs"]
mod tests;
