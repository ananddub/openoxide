//! Moving Traefik between a container and a Swarm service, against a host that answers like Docker.

use app::models::{AgentCommand, AgentCommandStatus, AgentStatus, Server, User};
use app::services::log_files::{self, LogKind};
use app::services::proxy;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

const MANAGER: &str = r#"{"LocalNodeState":"active","ControlAvailable":true,"NodeID":"n1","NodeAddr":"10.0.0.2","Nodes":1,"Managers":1,"Cluster":{"ID":"c1"}}"#;
const OVERLAY: &str = r#"[{"Id":"net1","Name":"openoxide-swarm","Driver":"overlay","Scope":"swarm"}]"#;
const HOST_PORTS: &str = r#"[{"ID":"svc","Spec":{"Name":"openoxide-traefik_traefik","TaskTemplate":{"ContainerSpec":{"Image":"traefik:v3"}}},"Endpoint":{"Ports":[{"Protocol":"tcp","TargetPort":80,"PublishedPort":80,"PublishMode":"host"},{"Protocol":"tcp","TargetPort":443,"PublishedPort":443,"PublishMode":"host"},{"Protocol":"udp","TargetPort":443,"PublishedPort":443,"PublishMode":"host"}]}}]"#;
const INGRESS_PORTS: &str = r#"[{"ID":"svc","Spec":{"Name":"openoxide-traefik_traefik","TaskTemplate":{"ContainerSpec":{"Image":"traefik:v3"}}},"Endpoint":{"Ports":[{"Protocol":"tcp","TargetPort":80,"PublishedPort":80,"PublishMode":"ingress"}]}}]"#;

async fn manager_server() -> laravel::Result<Server> {
    let user = create!(User {
        name: "Edge",
        email: "edge@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "edge",
        host: "10.0.0.2",
    })
    .await?;
    update!(server {
        agent_status: AgentStatus::Connected,
        last_heartbeat_at: Some(laravel::now()),
        agent_arch: Some("x86_64"),
        swarm_role: Some("manager"),
        swarm_state: Some("active"),
    })
    .await?;
    Server::find_or_fail(server.id).await
}

/// Answers every command the panel sends, returning them in order.
async fn host<T>(
    work: impl Future<Output = T>,
    respond: fn(&str) -> &'static str,
) -> laravel::Result<(T, Vec<String>)> {
    let answer = async {
        loop {
            let pending = AgentCommand::query()
                .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
                .get()
                .await?;
            for mut command in pending {
                // An answer starting with `!` is a command that failed.
                let answer = respond(&command.payload);
                let (status, code, output) = match answer.strip_prefix('!') {
                    Some(failure) => (AgentCommandStatus::Failed, 1, failure),
                    None => (AgentCommandStatus::Succeeded, 0, answer),
                };
                let log_path = LogKind::AgentCommand.path(command.id);
                log_files::write(&log_path, &output).await?;
                update!(command {
                    status: status,
                    exit_code: Some(code),
                    log_path: Some(log_path.as_str()),
                    finished_at: Some(laravel::now()),
                })
                .await?;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        #[allow(unreachable_code)]
        Ok::<(), laravel::Error>(())
    };
    let result = tokio::select! {
        result = work => result,
        stopped = answer => {
            stopped?;
            unreachable!()
        }
    };
    let commands = AgentCommand::query().order_by(AgentCommand::id.asc()).get().await?;
    Ok((result, commands.into_iter().map(|command| command.payload).collect()))
}

fn position(commands: &[String], needles: &[&str]) -> usize {
    commands
        .iter()
        .position(|command| needles.iter().all(|needle| command.contains(needle)))
        .unwrap_or_else(|| panic!("no command with {needles:?} in {commands:#?}"))
}

fn is(payload: &str, words: &[&str]) -> bool {
    words.iter().all(|word| payload.contains(&format!("\"{word}\"")))
}

fn healthy(payload: &str) -> &'static str {
    if payload.contains("{{json .Swarm}}") {
        MANAGER
    } else if is(payload, &["network", "inspect"]) {
        OVERLAY
    } else if is(payload, &["service", "inspect"]) {
        HOST_PORTS
    } else if is(payload, &["service", "ps"]) {
        r#"{"ID":"t1","CurrentState":"Running 2 seconds ago","DesiredState":"Running"}"#
    } else {
        "running|0|"
    }
}

/// The service answers `inspect` once with ingress ports, then is gone after `stack rm`.
fn unpublished(payload: &str) -> &'static str {
    static INSPECTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    if is(payload, &["service", "inspect"]) {
        match INSPECTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => INGRESS_PORTS,
            _ => "Error: no such service",
        }
    } else {
        healthy(payload)
    }
}

fn rejected(payload: &str) -> &'static str {
    if is(payload, &["service", "inspect"]) {
        "Error: no such service"
    } else if is(payload, &["service", "ps"]) {
        r#"{"ID":"t1","CurrentState":"Rejected 1 second ago","DesiredState":"Running","Error":"port 80 already in use"}"#
    } else {
        healthy(payload)
    }
}

#[laravel::test]
async fn traefik_becomes_a_swarm_service_after_its_container_is_removed(_app: Application) -> laravel::Result<()> {
    let server = manager_server().await?;

    let (result, commands) = host(
        proxy::apply_swarm_service(&server, Some("ops@example.com"), true, false, None),
        healthy,
    )
    .await?;
    result.unwrap();

    let removed = position(&commands, &[r#""rm""#, "openoxide-traefik"]);
    let deployed = position(
        &commands,
        &[
            r#""stack""#,
            r#""deploy""#,
            "/opt/openoxide/stacks/openoxide-traefik/stack.yml",
            "openoxide-traefik",
        ],
    );
    let staged = position(&commands, &["stack.yml"]);
    assert!(staged <= deployed && removed < deployed, "{commands:#?}");
    position(&commands, &[r#""network""#, r#""openoxide-internal""#]);
    Ok(())
}

#[laravel::test]
async fn a_service_that_does_not_publish_in_host_mode_restores_the_container(_app: Application) -> laravel::Result<()> {
    let server = manager_server().await?;

    let (result, commands) = host(
        proxy::apply_swarm_service(&server, None, true, false, None),
        unpublished,
    )
    .await?;

    let error = result.unwrap_err();
    assert!(
        error.contains("80/tcp") && error.contains("ingress") && error.contains("restored"),
        "{error}"
    );
    let deployed = position(&commands, &[r#""stack""#, r#""deploy""#]);
    let removed_stack = position(&commands, &[r#""stack""#, r#""rm""#, "openoxide-traefik"]);
    let recreated = commands
        .iter()
        .rposition(|command| command.contains("--name") && command.contains("openoxide-traefik"))
        .expect("the container is created again");
    assert!(deployed < removed_stack && removed_stack < recreated, "{commands:#?}");
    Ok(())
}

#[laravel::test]
async fn a_rejected_task_fails_loudly_and_restores_the_container(_app: Application) -> laravel::Result<()> {
    let server = manager_server().await?;

    let (result, commands) = host(proxy::apply_swarm_service(&server, None, true, false, None), rejected).await?;

    let error = result.unwrap_err();
    assert!(
        error.contains("port 80 already in use") && error.contains("restored"),
        "{error}"
    );
    position(&commands, &[r#""stack""#, r#""rm""#]);
    Ok(())
}

#[laravel::test]
async fn only_a_manager_can_run_traefik_as_a_swarm_service(_app: Application) -> laravel::Result<()> {
    let server = manager_server().await?;

    let (result, commands) = host(
        proxy::apply_swarm_service(&server, None, true, false, None),
        |payload| {
            if payload.contains("{{json .Swarm}}") {
                r#"{"LocalNodeState":"active","ControlAvailable":false,"NodeID":"w1"}"#
            } else {
                "running|0|"
            }
        },
    )
    .await?;

    assert!(result.unwrap_err().contains("Swarm manager"));
    assert!(
        !commands.iter().any(|command| command.contains(r#""stack""#)),
        "{commands:#?}"
    );
    Ok(())
}

fn without_networks(payload: &str) -> &'static str {
    if is(payload, &["network", "inspect"]) {
        "!Error: No such network"
    } else {
        healthy(payload)
    }
}

fn a_bridge_named_like_the_overlay(payload: &str) -> &'static str {
    if is(payload, &["network", "inspect"]) {
        r#"[{"Id":"b1","Name":"openoxide-swarm","Driver":"bridge","Scope":"local"}]"#
    } else {
        healthy(payload)
    }
}

#[laravel::test]
async fn both_overlays_are_created_with_the_right_options(_app: Application) -> laravel::Result<()> {
    let server = manager_server().await?;
    let docker = app::services::server_executor::ServerExecutor::new(&server)
        .unwrap()
        .docker(std::time::Duration::from_secs(10));

    let (created, commands) = host(app::services::swarm::ensure_overlay_networks(&docker), without_networks).await?;

    assert_eq!(created.unwrap(), ["openoxide-swarm", "openoxide-internal"]);
    let swarm = &commands[position(&commands, &[r#""create""#, r#""--attachable""#, r#""openoxide-swarm""#])];
    assert!(swarm.contains("overlay") && !swarm.contains("encrypted"), "{swarm}");
    let internal = &commands[position(
        &commands,
        &[r#""create""#, r#""encrypted=true""#, r#""openoxide-internal""#],
    )];
    assert!(
        internal.contains("overlay") && !internal.contains("--attachable"),
        "{internal}"
    );
    // The legacy bridge is never created, inspected or removed here.
    assert!(
        !commands.iter().any(|command| command.contains(r#""openoxide""#)),
        "{commands:#?}"
    );
    Ok(())
}

#[laravel::test]
async fn existing_overlays_are_left_alone(_app: Application) -> laravel::Result<()> {
    let server = manager_server().await?;
    let docker = app::services::server_executor::ServerExecutor::new(&server)
        .unwrap()
        .docker(std::time::Duration::from_secs(10));

    let (created, commands) = host(app::services::swarm::ensure_overlay_networks(&docker), healthy).await?;

    assert!(created.unwrap().is_empty());
    assert!(
        !commands.iter().any(|command| command.contains(r#""create""#)),
        "{commands:#?}"
    );
    Ok(())
}

#[laravel::test]
async fn a_network_of_the_same_name_that_is_not_an_overlay_is_reported_never_replaced(
    _app: Application,
) -> laravel::Result<()> {
    let server = manager_server().await?;
    let docker = app::services::server_executor::ServerExecutor::new(&server)
        .unwrap()
        .docker(std::time::Duration::from_secs(10));

    let (result, commands) = host(
        app::services::swarm::ensure_overlay_networks(&docker),
        a_bridge_named_like_the_overlay,
    )
    .await?;

    assert!(result.unwrap_err().contains("not a Swarm overlay"));
    assert!(
        !commands
            .iter()
            .any(|command| command.contains(r#""create""#) || command.contains(r#""rm""#)),
        "{commands:#?}"
    );
    Ok(())
}
