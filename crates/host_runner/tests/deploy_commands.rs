//! The deploy-key write and the Swarm commands, built by the real `os` builders and checked (for the
//! write, also run) by the host policy, with no shell anywhere.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use host_runner::capabilities::exec::{ExecError, ExecRequest, Policy, run, validate};
use os::OsCli;
use os::docker::DockerCli;
use os::docker::query::filter::{ServiceFilter, TaskDesiredState, TaskFilter};
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use os::file::FileMode;
use tokio::sync::mpsc;

/// Records every command; with a policy it also runs them as the host would.
#[derive(Debug, Default)]
struct Host {
    policy: Option<Policy>,
    seen: Mutex<Vec<AgentCommandRequest>>,
}

#[async_trait]
impl AgentTransport for Host {
    async fn execute(&self, request: AgentCommandRequest, output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        self.seen.lock().unwrap().push(request.clone());
        let Some(policy) = &self.policy else {
            return Ok(0);
        };
        let stdin = (!request.stdin.is_empty()).then(|| String::from_utf8(request.stdin).unwrap());
        let out = run(
            policy,
            &exec_request(&request.program, request.args, stdin),
            Duration::from_secs(10),
            1 << 20,
        )
        .unwrap_or_else(|error| panic!("{}: {error}", request.program));
        let _ = output.send(ExecStreamEvent::Stdout(out.stdout)).await;
        let _ = output.send(ExecStreamEvent::Stderr(out.stderr)).await;
        Ok(out.exit)
    }
}

impl Host {
    fn executor(self: &Arc<Self>) -> CommandExecutor {
        CommandExecutor::Agent(AgentExecutor::new(self.clone()))
    }
}

fn exec_request(program: &str, args: Vec<String>, stdin: Option<String>) -> ExecRequest {
    ExecRequest {
        program: program.into(),
        args,
        stdin,
        timeout_ms: None,
        cwd: None,
        stream: false,
    }
}

fn policy(root: &Path) -> Policy {
    Policy {
        fs_roots: vec![root.to_path_buf()],
        tee_prefixes: vec![root.to_path_buf()],
        ..Default::default()
    }
}

fn check(root: &Path, program: &str, args: &[String]) -> Result<(), ExecError> {
    match validate(&policy(root), &exec_request(program, args.to_vec(), None)) {
        // A machine without the program still proves the arguments passed the policy.
        Ok(_) | Err(ExecError::Spawn(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

fn assert_denied(root: &Path, program: &str, cases: &[&[&str]]) {
    for case in cases {
        let args: Vec<String> = case.iter().map(ToString::to_string).collect();
        assert!(
            matches!(check(root, program, &args), Err(ExecError::Denied(_))),
            "{program} {args:?}"
        );
    }
}

#[tokio::test]
async fn the_deploy_key_is_written_owner_only_without_a_shell() {
    let tmp = tempfile::tempdir().unwrap();
    let key = tmp.path().join("git-1");
    let host = Arc::new(Host {
        policy: Some(policy(tmp.path())),
        ..Default::default()
    });
    let executor = host.executor();
    let cli = OsCli::new(&executor);
    let files = cli.file_api();
    let content = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----\n";

    // Twice: a redeploy replaces the key already there.
    for _ in 0..2 {
        files
            .file(key.display().to_string())
            .write_stdin()
            .mode(FileMode::OwnerReadWrite)
            .execute(content)
            .await
            .unwrap();
    }

    assert_eq!(std::fs::read_to_string(&key).unwrap(), content);
    assert_eq!(key.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
    let seen = host.seen.lock().unwrap();
    assert!(
        seen.iter()
            .all(|r| ["install", "dd", "mv"].contains(&r.program.as_str()))
    );
}

#[test]
fn file_programs_stay_inside_the_writable_roots() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let inside = tmp.path().join("a").display().to_string();
    let of_inside = format!("of={inside}");
    let root = tmp.path().display().to_string();
    let escape = format!("{root}/../escape");
    std::os::unix::fs::symlink(outside.path().join("target"), tmp.path().join("link")).unwrap();
    std::os::unix::fs::symlink(outside.path(), tmp.path().join("dirlink")).unwrap();
    let link = format!("{root}/link");
    let through = format!("{root}/dirlink/key");
    let of_link = format!("of={link}");
    let of_through = format!("of={through}");

    assert_denied(
        tmp.path(),
        "install",
        &[
            &["-m", "0600", "/dev/null", "/etc/passwd"],
            &["-m", "0600", "/dev/null", &escape],
            &["-m", "0600", "/dev/null", &root],
            &["-m", "0600", "/dev/null", &through],
            &["-m", "4755", "/dev/null", &inside],
            &["-m", "0600", "/etc/shadow", &inside],
            &["-d", "-m", "0700", &inside],
        ],
    );
    assert_denied(
        tmp.path(),
        "dd",
        &[
            &["of=/etc/passwd", "status=none"],
            &[&of_link, "status=none"],
            &[&of_through, "status=none"],
            &[&of_inside],
            &["if=/etc/shadow", &of_inside, "status=none"],
        ],
    );
    assert_denied(
        tmp.path(),
        "mv",
        &[
            &["-f", "/etc/passwd", &inside],
            &["-f", &inside, "/etc/passwd"],
            &["-f", &inside, &link],
            &["-f", &inside, &through],
            &[&inside, &inside],
        ],
    );
}

#[tokio::test]
async fn every_swarm_command_passes_the_policy() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("compose/1/docker-compose.yml").display().to_string();
    let host = Arc::new(Host::default());
    let docker = DockerCli::from_executor(host.executor());
    let stacks = docker.stacks();
    let services = docker.services();
    let running = || TaskFilter::DesiredState(TaskDesiredState::Running);

    stacks
        .deploy("1")
        .compose_file(&file)
        .prune()
        .with_registry_auth()
        .flags(["--resolve-image", "never", "--detach=false"])
        .env("TAG", "v1")
        .run()
        .await
        .unwrap();
    stacks.remove("1").run().await.unwrap();
    stacks.list().run().await.unwrap();
    stacks.services("1").format("{{.Name}}").run().await.unwrap();
    stacks.ps("1").filter(running()).run().await.unwrap();
    services
        .list()
        .filter(ServiceFilter::name("1_web"))
        .run()
        .await
        .unwrap();
    services.ps("1_web").filter(running()).run().await.unwrap();
    services.inspect_cmd("1_web").run().await.unwrap();
    services.update("1_web").force().run().await.unwrap();
    services
        .update("1_web")
        .replicas(0)
        .image("nginx:1")
        .run()
        .await
        .unwrap();
    services
        .scale()
        .service("1_web", 2)
        .service("1_db", 1)
        .run()
        .await
        .unwrap();
    services.logs("1_web").tail("200").run().await.unwrap();
    services.remove("1_web").run().await.unwrap();

    let seen = host.seen.lock().unwrap();
    assert_eq!(seen.len(), 13);
    for request in seen.iter() {
        check(tmp.path(), &request.program, &request.args)
            .unwrap_or_else(|error| panic!("{:?}: {error}", request.args));
    }
}

#[test]
fn swarm_commands_cannot_widen_what_docker_may_do() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("stack.yml").display().to_string();

    assert_denied(
        tmp.path(),
        "docker",
        &[
            &["stack"],
            &["stack", "config", "-c", &file, "1"],
            &["stack", "deploy", "1"],
            &["stack", "deploy", "--compose-file", "/etc/stack.yml", "1"],
            &["stack", "deploy", "--compose-file=/etc/stack.yml", "1"],
            &["stack", "deploy", "--compose-file", &file, "-c", "relative.yml", "1"],
            &["stack", "deploy", "--compose-file", "-", "1"],
            &["stack", "deploy", "--compose-file", &file],
            &["stack", "deploy", "--compose-file", &file, "1", "2"],
            &["stack", "deploy", "--compose-file", &file, "--orchestrator", "x", "1"],
            &["stack", "rm"],
            &["stack", "rm", "--help"],
            &["service", "create", "nginx"],
            &["service", "rollback", "--rollback-order", "1_web"],
            &["service", "rollback", "1_web", "2_web"],
            &["service", "update", "--mount-add", "type=bind,src=/,dst=/h", "1_web"],
            &["service", "update", "--cap-add=ALL", "1_web"],
            &["service", "update", "--args", "sh", "1_web"],
            &["service", "update", "--image"],
            &["service", "scale", "1_web"],
            &["service", "scale", "1_web=-1"],
            &["service", "logs", "1_web", "1_db"],
            &["service", "inspect", "../x"],
        ],
    );
}
