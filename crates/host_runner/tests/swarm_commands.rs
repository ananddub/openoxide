//! The cluster commands built by the real `os` builders pass the host policy; anything wider is denied.

use std::path::Path;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use host_runner::capabilities::exec::{ExecError, ExecRequest, Policy, validate};
use os::docker::DockerCli;
use os::docker::core::types::{NodeAvailability, NodeRole, SwarmRole};
use os::exec::{AgentCommandRequest, AgentExecutor, AgentTransport, CommandExecutor, ExecResult, ExecStreamEvent};
use tokio::sync::mpsc;

#[derive(Debug, Default)]
struct Recorder {
    seen: Mutex<Vec<AgentCommandRequest>>,
}

#[async_trait]
impl AgentTransport for Recorder {
    async fn execute(&self, request: AgentCommandRequest, _output: mpsc::Sender<ExecStreamEvent>) -> ExecResult<i32> {
        self.seen.lock().unwrap().push(request);
        Ok(0)
    }
}

fn check(root: &Path, program: &str, args: &[String]) -> Result<(), ExecError> {
    let policy = Policy {
        fs_roots: vec![root.to_path_buf()],
        tee_prefixes: vec![root.to_path_buf()],
        ..Default::default()
    };
    let request = ExecRequest {
        program: program.into(),
        args: args.to_vec(),
        stdin: None,
        timeout_ms: None,
        cwd: None,
        stream: false,
    };
    match validate(&policy, &request) {
        // A machine without docker still proves the arguments passed the policy.
        Ok(_) | Err(ExecError::Spawn(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

#[tokio::test]
async fn every_cluster_command_passes_the_policy() {
    let tmp = tempfile::tempdir().unwrap();
    let host = Arc::new(Recorder::default());
    let docker = DockerCli::from_executor(CommandExecutor::Agent(AgentExecutor::new(host.clone())));

    docker
        .swarm()
        .init()
        .advertise_addr("10.0.0.5")
        .listen_addr("0.0.0.0:2377")
        .run()
        .await
        .unwrap();
    docker.swarm().leave().force().run().await.unwrap();
    docker.swarm().join_token().get(SwarmRole::Worker).await.unwrap();
    docker.swarm().join_token().rotate(SwarmRole::Manager).await.unwrap();
    docker.nodes().list().run().await.unwrap();
    docker.nodes().list().run_json().await.ok();
    docker
        .nodes()
        .inspect_all(&["abc123".to_string(), "def456".to_string()])
        .await
        .ok();
    docker
        .nodes()
        .update("abc123")
        .role(NodeRole::Manager)
        .availability(NodeAvailability::Drain)
        .label("zone", "eu")
        .remove_label("old")
        .run()
        .await
        .unwrap();
    docker.nodes().remove("abc123").force().run().await.unwrap();
    docker.swarm().inspect().await.ok();

    let seen = host.seen.lock().unwrap();
    assert!(seen.len() >= 8, "{} commands recorded", seen.len());
    for request in seen.iter() {
        check(tmp.path(), &request.program, &request.args)
            .unwrap_or_else(|error| panic!("{:?}: {error}", request.args));
    }
}

#[test]
fn cluster_commands_cannot_widen_what_docker_may_do() {
    let tmp = tempfile::tempdir().unwrap();
    let cases: &[&[&str]] = &[
        &["swarm"],
        &["swarm", "join", "--token", "x", "1.2.3.4:2377"],
        &["swarm", "init", "--force-new-cluster"],
        &["swarm", "update", "--autolock"],
        &["swarm", "unlock-key"],
        &["swarm", "join-token", "admin"],
        &["swarm", "join-token", "--quiet"],
        &["node"],
        &["node", "promote", "abc"],
        &["node", "update", "--role", "owner", "abc"],
        &["node", "update", "--availability", "gone", "abc"],
        &["node", "update", "--role", "worker"],
        &["node", "update", "--role", "worker", "--force", "abc"],
        &["node", "update", "--role", "worker", "--help"],
        &["node", "rm"],
        &["node", "rm", "--help"],
        &["node", "rm", "-x", "abc"],
        &["node", "inspect", "../x"],
    ];
    for case in cases {
        let args: Vec<String> = case.iter().map(ToString::to_string).collect();
        assert!(
            matches!(check(tmp.path(), "docker", &args), Err(ExecError::Denied(_))),
            "docker {args:?}"
        );
    }
}
