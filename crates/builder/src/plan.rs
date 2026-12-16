//! Turns a source checkout on a host into a Docker image.
//!
//! A [`Build`] is planned into argument vectors (never a shell string), so it can be inspected
//! and tested without a host, then run through any `CommandExecutor`. Fetching the source and
//! running the image belong to the caller.

use crate::lines::LineSplitter;
use os::OsCli;
use os::docker::BuildProgress;
use os::exec::{ArgBuilder, CommandExecutor, ExecError, ExecExitStatus, ExecOutput, ExecResult, ExecStreamEvent};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

const NIXPACKS_VERSION: &str = "1.41.0";
const RAILPACK_VERSION: &str = "0.15.4";
const PACK_VERSION: &str = "0.39.1";
const HEROKU_VERSION: &str = "22";
const PAKETO_BUILDER: &str = "paketobuildpacks/builder-jammy-full";
const SPA_NGINX: &str = include_str!("utils/builder/application/assets/spa.nginx.conf");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildStrategy {
    /// Paths are relative to the source directory; empty means `Dockerfile` and `.`.
    Dockerfile {
        dockerfile: String,
        context: String,
        target: Option<String>,
    },
    Nixpacks,
    Railpack {
        version: Option<String>,
    },
    Heroku {
        version: Option<String>,
    },
    Paketo,
    /// Serves `publish_directory` with nginx; `spa` falls back to `index.html`.
    Static {
        publish_directory: String,
        spa: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Build {
    pub source_dir: String,
    pub image: String,
    pub strategy: BuildStrategy,
    /// Docker build args, or build-time environment for the buildpack tools.
    pub variables: Vec<(String, String)>,
    /// Replaces the command a buildpack would detect. Nixpacks and Railpack take build and start; only Nixpacks takes install.
    pub install_command: Option<String>,
    pub build_command: Option<String>,
    pub start_command: Option<String>,
}

impl BuildStrategy {
    /// Whether the image itself is built with the custom build and start commands.
    pub fn takes_commands(&self) -> bool {
        matches!(self, Self::Nixpacks | Self::Railpack { .. })
    }

    /// Whether the install step can be replaced; only Nixpacks exposes one.
    pub fn takes_install_command(&self) -> bool {
        matches!(self, Self::Nixpacks)
    }
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PlanError {
    #[error("{0} must be a path inside the repository")]
    OutsideRepository(&'static str),
}

/// A host tool a strategy needs besides Docker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Nixpacks,
    Railpack,
    Pack,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Command {
    pub program: &'static str,
    pub args: Vec<String>,
    /// Variables set on the process itself, through `env`.
    pub env: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub tool: Option<Tool>,
    /// Written before the commands run, as `(path, content)`.
    pub files: Vec<(String, String)>,
    pub commands: Vec<Command>,
}

impl Build {
    pub fn plan(&self) -> Result<Plan, PlanError> {
        let source = self.source_dir.trim_end_matches('/');
        let mut files = Vec::new();

        let (tool, commands) = match &self.strategy {
            BuildStrategy::Dockerfile {
                dockerfile,
                context,
                target,
            } => {
                let dockerfile = inside(source, "dockerfile", dockerfile, "Dockerfile")?;
                let context = inside(source, "context", context, ".")?;
                let mut args = self.docker_build(&dockerfile);
                args.pair_opt("--target", target.as_deref().filter(|target| !target.is_empty()));
                for (key, value) in &self.variables {
                    args.pair("--build-arg", format!("{key}={value}"));
                }
                (None, vec![docker(args, context)])
            }
            BuildStrategy::Nixpacks => {
                let mut args = ArgBuilder::cmd(&["build", source]);
                args.pair("--name", &self.image);
                args.pair_opt("--install-cmd", non_empty(&self.install_command));
                self.push_commands(&mut args);
                self.push_env(&mut args);
                (Some(Tool::Nixpacks), vec![command("nixpacks", args)])
            }
            BuildStrategy::Railpack { version } => {
                let version = non_empty(version).unwrap_or(RAILPACK_VERSION);
                let plan = format!("{source}/railpack-plan.json");
                let mut prepare = ArgBuilder::cmd(&["prepare", source]);
                prepare.pair("--plan-out", &plan);
                self.push_commands(&mut prepare);
                self.push_env(&mut prepare);

                let mut build = self.docker_build(&plan);
                build.pair(
                    "--build-arg",
                    format!("BUILDKIT_SYNTAX=ghcr.io/railwayapp/railpack-frontend:v{version}"),
                );
                // The plan names each variable as a secret, which the build has to supply.
                for (key, _) in &self.variables {
                    build.pair("--secret", format!("id={key},env={key}"));
                }
                let mut build = docker(build, source.into());
                build.env.clone_from(&self.variables);
                (Some(Tool::Railpack), vec![command("railpack", prepare), build])
            }
            BuildStrategy::Heroku { version } => {
                let builder = format!("heroku/builder:{}", non_empty(version).unwrap_or(HEROKU_VERSION));
                (Some(Tool::Pack), vec![self.pack(source, &builder)])
            }
            BuildStrategy::Paketo => (Some(Tool::Pack), vec![self.pack(source, PAKETO_BUILDER)]),
            BuildStrategy::Static { publish_directory, spa } => {
                // The value lands in a `COPY` line, so whitespace would add arguments or instructions.
                let publish = publish_directory.trim();
                if publish.chars().any(char::is_whitespace) || publish.split('/').any(|part| part == "..") {
                    return Err(PlanError::OutsideRepository("publish directory"));
                }
                let publish = if publish.is_empty() { "." } else { publish };

                let dockerfile = format!("{source}/Dockerfile.openoxide");
                let mut content = String::from("FROM nginx:alpine\nWORKDIR /usr/share/nginx/html\n");
                if *spa {
                    files.push((format!("{source}/nginx.conf"), SPA_NGINX.into()));
                    content.push_str("COPY nginx.conf /etc/nginx/nginx.conf\n");
                }
                content.push_str(&format!("COPY {publish} .\nCMD [\"nginx\",\"-g\",\"daemon off;\"]\n"));
                // `publish` may be the whole checkout, whose `.git` holds the repository credentials.
                files.push((format!("{dockerfile}.dockerignore"), "**/.git\n".into()));
                files.push((dockerfile.clone(), content));
                (None, vec![docker(self.docker_build(&dockerfile), source.into())])
            }
        };

        Ok(Plan { tool, files, commands })
    }

    fn docker_build(&self, dockerfile: &str) -> ArgBuilder {
        let mut args = ArgBuilder::cmd(&["image", "build"]);
        args.pair("--file", dockerfile)
            .pair("--tag", &self.image)
            .pair("--progress", BuildProgress::Plain.as_str());
        args
    }

    fn pack(&self, source: &str, builder: &str) -> Command {
        let mut args = ArgBuilder::cmd(&["build", &self.image]);
        args.pair("--path", source).pair("--builder", builder);
        self.push_env(&mut args);
        command("pack", args)
    }

    fn push_commands(&self, args: &mut ArgBuilder) {
        args.pair_opt("--build-cmd", non_empty(&self.build_command))
            .pair_opt("--start-cmd", non_empty(&self.start_command));
    }

    fn push_env(&self, args: &mut ArgBuilder) {
        for (key, value) in &self.variables {
            args.env_var(key, value);
        }
    }
}

impl Plan {
    /// Installs the tool if the host lacks it, writes the files and runs each command in order,
    /// returning their outputs. Stops at the first failure.
    pub async fn run(&self, executor: &CommandExecutor, cancel: &CancellationToken) -> ExecResult<Vec<ExecOutput>> {
        let mut outputs = Vec::with_capacity(self.commands.len());
        self.run_with(executor, cancel, |output| outputs.push(output)).await?;
        Ok(outputs)
    }

    /// Like [`run`](Self::run), forwarding each command's output when it finishes so earlier
    /// steps are kept if a later command fails. Use [`run_streamed`](Self::run_streamed) to see
    /// output while a command is still running.
    pub async fn run_with(
        &self,
        executor: &CommandExecutor,
        cancel: &CancellationToken,
        mut on_output: impl FnMut(ExecOutput),
    ) -> ExecResult<()> {
        self.prepare(executor, cancel).await?;
        for command in &self.commands {
            let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
            let status = command
                .stream(executor, cancel, |event| match event {
                    ExecStreamEvent::Stdout(bytes) => stdout.extend(bytes),
                    ExecStreamEvent::Stderr(bytes) => stderr.extend(bytes),
                })
                .await?;
            let output = ExecOutput {
                status,
                stdout: String::from_utf8_lossy(&stdout).into_owned(),
                stderr: String::from_utf8_lossy(&stderr).into_owned(),
            };
            if !output.success() {
                return Err(ExecError::CommandFailed {
                    code: output.status.code(),
                    stderr: output.combined_output(),
                });
            }
            on_output(output);
        }
        Ok(())
    }

    /// Runs the plan like [`run_with`](Self::run_with) but calls `on_line` for each clean output
    /// line (progress redraws collapsed, ANSI removed) while the command is still running.
    pub async fn run_streamed(
        &self,
        executor: &CommandExecutor,
        cancel: &CancellationToken,
        mut on_line: impl FnMut(&str),
    ) -> ExecResult<()> {
        self.prepare(executor, cancel).await?;
        for command in &self.commands {
            let (mut out, mut err) = (LineSplitter::new(), LineSplitter::new());
            let mut tail = std::collections::VecDeque::with_capacity(ERROR_TAIL_LINES);
            let mut emit = |line: String| {
                on_line(&line);
                if tail.len() == ERROR_TAIL_LINES {
                    tail.pop_front();
                }
                tail.push_back(line);
            };
            let status = command
                .stream(executor, cancel, |event| match event {
                    ExecStreamEvent::Stdout(bytes) => out.push(&bytes).into_iter().for_each(&mut emit),
                    ExecStreamEvent::Stderr(bytes) => err.push(&bytes).into_iter().for_each(&mut emit),
                })
                .await?;
            out.finish().into_iter().chain(err.finish()).for_each(&mut emit);
            if !status.success() {
                return Err(ExecError::CommandFailed {
                    code: status.code(),
                    stderr: tail.into_iter().collect::<Vec<_>>().join("\n"),
                });
            }
        }
        Ok(())
    }

    async fn prepare(&self, executor: &CommandExecutor, cancel: &CancellationToken) -> ExecResult<()> {
        // The gRPC host runs the tools from its toolbox and has no shell to install them with.
        if let Some(tool) = self.tool.filter(|_| !matches!(executor, CommandExecutor::Agent(_))) {
            tokio_util::future::FutureExt::with_cancellation_token(tool.ensure(executor), cancel)
                .await
                .ok_or(ExecError::StreamCancelled)??;
        }
        for (path, content) in &self.files {
            executor
                .run_with_stdin_cancelled("tee", [path], content.as_bytes(), cancel)
                .await?;
        }
        Ok(())
    }
}

impl Command {
    /// Runs the command, handing each output chunk to `on_event` as it arrives.
    async fn stream(
        &self,
        executor: &CommandExecutor,
        cancel: &CancellationToken,
        mut on_event: impl FnMut(ExecStreamEvent),
    ) -> ExecResult<ExecExitStatus> {
        let (sender, mut receiver) = mpsc::channel(256);
        let run = async {
            let result = if self.env.is_empty() {
                executor
                    .run_stream_cancelled(self.program, &self.args, sender, cancel)
                    .await
            } else {
                let vars = self.env.iter().map(|(key, value)| format!("{key}={value}"));
                let args = vars.chain([self.program.to_string()]).chain(self.args.iter().cloned());
                executor.run_stream_cancelled("env", args, sender, cancel).await
            };
            // Local and SSH executors fail non-zero exits themselves; callers format the error
            // from the streamed lines, so report just the status here.
            match result {
                Err(ExecError::CommandFailed { code, .. }) => Ok(code),
                Ok(status) => Ok(status.code()),
                Err(error) => Err(error),
            }
            .map(|code| code.map_or(ExecExitStatus::Agent(-1), ExecExitStatus::Agent))
        };
        let drain = async {
            while let Some(event) = receiver.recv().await {
                on_event(event);
            }
        };
        let (status, ()) = tokio::join!(run, drain);
        status
    }
}

const ERROR_TAIL_LINES: usize = 20;

impl Tool {
    fn program(self) -> &'static str {
        match self {
            Self::Nixpacks => "nixpacks",
            Self::Railpack => "railpack",
            Self::Pack => "pack",
        }
    }

    async fn ensure(self, executor: &CommandExecutor) -> ExecResult<()> {
        let os = OsCli::new(executor);
        if os
            .has_command(self.program())
            .run()
            .await
            .is_ok_and(|out| out.success())
        {
            return Ok(());
        }
        match self {
            Self::Nixpacks => {
                os.shell_installer("https://nixpacks.com/install.sh")
                    .shell("bash")
                    .env("NIXPACKS_VERSION", NIXPACKS_VERSION)
                    .run()
                    .await
            }
            Self::Railpack => {
                os.shell_installer("https://railpack.com/install.sh")
                    .shell("bash")
                    .env("RAILPACK_VERSION", RAILPACK_VERSION)
                    .run()
                    .await
            }
            Self::Pack => os.pack_installer(PACK_VERSION).run().await.map(|_| ()),
        }
    }
}

fn command(program: &'static str, args: ArgBuilder) -> Command {
    Command {
        program,
        args: args.build(),
        env: Vec::new(),
    }
}

fn docker(mut args: ArgBuilder, context: String) -> Command {
    args.push(context);
    command("docker", args)
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|value| !value.is_empty())
}

fn inside(source: &str, what: &'static str, path: &str, default: &str) -> Result<String, PlanError> {
    let path = path.trim().trim_start_matches('/');
    let path = if path.is_empty() { default } else { path };
    if path.split('/').any(|part| part == "..") {
        return Err(PlanError::OutsideRepository(what));
    }
    Ok(match path {
        "." => source.into(),
        path => format!("{source}/{path}"),
    })
}

#[cfg(test)]
#[path = "plan_test.rs"]
mod tests;
