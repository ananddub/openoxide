//! The accept/deny matrix of the cluster verbs: what the panel sends passes, and anything that could
//! add mounts, capabilities, force a cluster or smuggle a flag through a name is refused.

use std::path::Path;

use host_runner::capabilities::exec::{ExecError, ExecRequest, Policy, validate};

const TOKEN: &str = "SWMTKN-1-49nj1cmql0jkz5s954yi3oex3nedyz0fb0xx14ie39trti4wxv-8vxv8rssmk743ojnwacrr2e7c";

fn check(root: &Path, args: &[&str]) -> Result<(), ExecError> {
    let policy = Policy {
        fs_roots: vec![root.to_path_buf()],
        tee_prefixes: vec![root.to_path_buf()],
        ..Default::default()
    };
    let request = ExecRequest {
        program: "docker".into(),
        args: args.iter().map(ToString::to_string).collect(),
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

#[test]
fn the_cluster_commands_the_panel_sends_are_accepted() {
    let tmp = tempfile::tempdir().unwrap();
    let stack = tmp.path().join("stacks/openoxide-traefik/stack.yml");
    let stack = stack.to_str().unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec![
            "stack",
            "deploy",
            "-c",
            stack,
            "--prune",
            "--with-registry-auth",
            "-d",
            "openoxide-traefik",
        ],
        vec!["stack", "ls", "--format", "{{json .}}"],
        vec!["stack", "rm", "openoxide-traefik"],
        vec![
            "service",
            "inspect",
            "--format",
            "{{json .Endpoint.Ports}}",
            "openoxide-traefik_traefik",
        ],
        vec![
            "service",
            "update",
            "--force",
            "--with-registry-auth",
            "--image",
            "img@sha256:abc",
            "openoxide-panel_panel",
        ],
        vec!["node", "ls", "--format", "{{json .}}"],
        vec!["node", "update", "--role", "manager", "abc123"],
        vec![
            "node",
            "update",
            "--availability",
            "drain",
            "--label-add",
            "openoxide.edge=true",
            "abc123",
        ],
        vec!["node", "update", "--label-rm", "openoxide.edge", "abc123"],
        vec![
            "swarm",
            "init",
            "--advertise-addr",
            "10.0.0.5",
            "--listen-addr",
            "0.0.0.0:2377",
        ],
        vec!["swarm", "join-token", "-q", "worker"],
        vec![
            "swarm",
            "join",
            "--token",
            TOKEN,
            "--advertise-addr",
            "10.0.0.6",
            "--listen-addr",
            "0.0.0.0:2377",
            "10.0.0.5:2377",
        ],
        vec!["swarm", "join", "--token", TOKEN, "[2001:db8::1]:2377"],
        vec![
            "network",
            "create",
            "--driver",
            "overlay",
            "--attachable",
            "openoxide-swarm",
        ],
        vec![
            "network",
            "create",
            "--driver",
            "overlay",
            "--opt",
            "encrypted=true",
            "openoxide-internal",
        ],
    ];
    for case in cases {
        assert!(check(tmp.path(), &case).is_ok(), "docker {case:?}");
    }
}

#[test]
fn anything_that_widens_what_docker_may_do_is_denied() {
    let tmp = tempfile::tempdir().unwrap();
    let inside = tmp.path().join("stack.yml");
    let inside = inside.to_str().unwrap();
    let traversal = format!("{}/../../etc/passwd", tmp.path().display());
    let cases: Vec<Vec<&str>> = vec![
        // The compose file must sit under an allowed root.
        vec!["stack", "deploy", "-c", "/etc/passwd", "x"],
        vec!["stack", "deploy", "-c", &traversal, "x"],
        vec!["stack", "deploy", "x"],
        vec!["stack", "deploy", "-c", inside, "--orchestrator", "kubernetes", "x"],
        vec!["stack", "config", "x"],
        // Services cannot be created, and `update` cannot add mounts or capabilities.
        vec!["service", "create", "--name", "x", "alpine"],
        vec!["service", "update", "--mount-add", "type=bind,src=/,dst=/host", "x"],
        vec!["service", "update", "--cap-add", "ALL", "x"],
        vec!["service", "update", "--secret-add", "s", "x"],
        vec!["service", "update", "--network-add", "host", "x"],
        vec!["service", "rm"],
        // Cluster verbs stay narrow.
        vec!["swarm", "init", "--force-new-cluster"],
        vec!["swarm", "join", "--token", "not-a-token", "10.0.0.5:2377"],
        vec!["swarm", "join", "--token", TOKEN, "10.0.0.5:2377;reboot"],
        vec!["swarm", "join", "--token", TOKEN, "$(id)"],
        vec![
            "swarm",
            "join",
            "--token",
            TOKEN,
            "--advertise-addr",
            "-x",
            "10.0.0.5:2377",
        ],
        vec!["swarm", "join", "--token", TOKEN],
        vec![
            "swarm",
            "join",
            "--token",
            TOKEN,
            "--availability",
            "drain",
            "10.0.0.5:2377",
        ],
        vec!["swarm", "ca", "--rotate"],
        vec!["swarm", "update", "--autolock=true"],
        vec!["swarm", "unlock-key"],
        vec!["node", "update", "--role", "manager", "$(id)"],
        vec!["node", "update", "--role", "manager", ";reboot"],
        vec!["node", "update", "--role", "manager", "-abc"],
        vec!["node", "update", "--role", "manager", "../abc"],
        vec!["node", "update", "--role", "root", "abc"],
        vec!["node", "promote", "abc"],
        vec!["node", "rm", "--help"],
        vec!["config", "create", "x", "y"],
        vec!["secret", "create", "x", "y"],
    ];
    for case in cases {
        assert!(
            matches!(check(tmp.path(), &case), Err(ExecError::Denied(_))),
            "docker {case:?} should be denied"
        );
    }
}

#[test]
fn service_rollbacks_and_safe_update_flags_are_accepted() {
    let tmp = tempfile::tempdir().unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec!["service", "rollback", "--detach", "openoxide-svc-3_app"],
        vec!["service", "rollback", "openoxide-svc-3_app"],
        vec![
            "service",
            "update",
            "--update-order",
            "start-first",
            "--rollback-order",
            "stop-first",
            "--update-failure-action",
            "rollback",
            "--rollback-parallelism",
            "1",
            "--rollback-delay",
            "5s",
            "openoxide-svc-3_app",
        ],
        vec![
            "service",
            "update",
            "--network-add",
            "openoxide-swarm",
            "--network-rm",
            "legacy-net",
            "--constraint-add",
            "node.role==worker",
            "--constraint-rm",
            "node.labels.zone!=eu",
            "openoxide-svc-3_app",
        ],
        vec![
            "service",
            "update",
            "--limit-cpu",
            "0.5",
            "--reserve-cpu",
            "0.25",
            "--reserve-memory",
            "128m",
            "--health-interval",
            "30s",
            "--health-retries",
            "3",
            "openoxide-svc-3_app",
        ],
    ];
    for case in cases {
        assert!(check(tmp.path(), &case).is_ok(), "docker {case:?} should be allowed");
    }
}

#[test]
fn update_flag_values_cannot_carry_anything_but_their_shape() {
    let tmp = tempfile::tempdir().unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec!["service", "rollback", "--mount-add", "x", "svc"],
        vec!["service", "rollback", "svc", "other"],
        vec!["service", "update", "--update-order", "sideways", "svc"],
        vec!["service", "update", "--network-add", "none", "svc"],
        vec!["service", "update", "--network-add", "bridge;id", "svc"],
        vec!["service", "update", "--constraint-add", "node.role==worker;id", "svc"],
        vec!["service", "update", "--constraint-add", "label=x", "svc"],
        vec!["service", "update", "--limit-cpu", "$(id)", "svc"],
        vec!["service", "update", "--health-retries", "-1", "svc"],
        vec!["service", "update", "--health-cmd", "curl x", "svc"],
        vec!["service", "update", "--entrypoint", "sh", "svc"],
        vec!["service", "update", "--host-add", "evil:1.2.3.4", "svc"],
        vec!["service", "update", "--config-add", "c", "svc"],
    ];
    for case in cases {
        assert!(
            matches!(check(tmp.path(), &case), Err(ExecError::Denied(_))),
            "docker {case:?} should be denied"
        );
    }
}

#[test]
fn secret_and_config_commands_the_deploy_sends_are_accepted() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("configs/app.conf");
    let file = file.to_str().unwrap();
    let cases: Vec<Vec<&str>> = vec![
        vec![
            "config",
            "create",
            "--label",
            "openoxide.service_id=abc-123",
            "openoxide-cfg-1f2e3d",
            "-",
        ],
        vec!["config", "create", "openoxide-cfg-1f2e3d", file],
        vec!["config", "ls", "--format", "{{json .}}"],
        vec!["config", "ls", "--filter", "name=openoxide", "-q"],
        vec!["config", "rm", "openoxide-cfg-1f2e3d", "openoxide-cfg-2"],
        vec![
            "secret",
            "create",
            "-l",
            "openoxide.service_id=abc",
            "openoxide_db_password",
            "-",
        ],
        vec!["secret", "ls", "--format", "{{json .}}"],
        vec!["secret", "rm", "openoxide_db_password"],
    ];
    for case in cases {
        assert!(check(tmp.path(), &case).is_ok(), "docker {case:?}");
    }
}

#[test]
fn secret_and_config_commands_cannot_read_outside_the_roots_or_smuggle_flags() {
    let tmp = tempfile::tempdir().unwrap();
    let traversal = format!("{}/../../etc/shadow", tmp.path().display());
    let cases: Vec<Vec<&str>> = vec![
        vec!["secret", "create", "s", "/etc/shadow"],
        vec!["secret", "create", "s", &traversal],
        vec!["config", "create", "c", "/root/.ssh/id_rsa"],
        vec!["config", "create", "c", "relative/path"],
        vec!["secret", "create", "s"],
        vec!["secret", "create", "../s", "-"],
        vec!["secret", "create", "-s", "-"],
        vec!["secret", "create", "$(id)", "-"],
        vec!["secret", "create", "--driver", "custom", "s", "-"],
        vec!["secret", "create", "--template-driver", "golang", "s", "-"],
        vec!["config", "create", "--label", "bad key=v", "c", "-"],
        vec!["config", "create", "--label", "novalue", "c", "-"],
        vec!["config", "create", "--label", "k=$(id)", "c", "-"],
        vec!["secret", "inspect", "s"],
        vec!["config", "inspect", "c"],
        vec!["secret", "rm"],
        vec!["config", "rm", "--help"],
        vec!["config", "rm", ";reboot"],
        vec!["secret", "rm", "-abc"],
        vec!["secret", "ls", "--bogus"],
        vec!["secret"],
    ];
    for case in cases {
        assert!(
            matches!(check(tmp.path(), &case), Err(ExecError::Denied(_))),
            "docker {case:?} should be denied"
        );
    }
}
