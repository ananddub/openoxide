use app::config::timeouts::Timeouts;
use app::jobs::setup_server::{agent_note, ensure_traefik};
use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, ProxyStatus, Server, ServerSetup, ServerSetupStatus, User,
};
use app::services::agent::types::{render_legacy_traefik_config, render_traefik_config};
use app::services::analytics::collector;
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use std::time::Duration;

async fn live_server() -> laravel::Result<(Server, ServerSetup)> {
    let user = create!(User {
        name: "Owner",
        email: "traefik-owner@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "proxy-node",
        host: "10.0.0.20",
    })
    .await?;
    update!(server {
        agent_status: AgentStatus::Connected,
        agent_connected_at: Some(laravel::now()),
        last_heartbeat_at: Some(laravel::now()),
        agent_version: Some("0.1.0"),
    })
    .await?;
    let setup = create!(ServerSetup {
        server_id: server.id,
        user_id: user.id,
        status: ServerSetupStatus::Running,
    })
    .await?;

    Ok((server, setup))
}

/// Stands in for the host: answers every queued command with `reply(payload)`.
async fn host(server_id: u64, reply: impl Fn(&str) -> (i32, &'static str)) {
    loop {
        let pending = AgentCommand::query()
            .filter(AgentCommand::server_id.eq(server_id))
            .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
            .first()
            .await
            .unwrap();
        if let Some(mut command) = pending {
            let (code, output) = reply(&command.payload);
            let log_path = LogKind::AgentCommand.path(command.id);
            log_files::write(&log_path, &output).await.unwrap();
            update!(command {
                status: AgentCommandStatus::Succeeded,
                exit_code: Some(code),
                log_path: Some(log_path.as_str()),
                finished_at: Some(laravel::now()),
            })
            .await
            .unwrap();
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

async fn run_step(
    server: &mut Server,
    setup: &mut ServerSetup,
    reply: impl Fn(&str) -> (i32, &'static str),
) -> laravel::Result<(bool, String, Vec<String>)> {
    let server_id = server.id;
    let mut output = String::new();
    let running = tokio::select! {
        running = ensure_traefik(server, setup, &mut output) => running?,
        () = host(server_id, reply) => unreachable!(),
    };
    let commands = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(server_id))
        .get()
        .await?
        .into_iter()
        .map(|command| command.payload)
        .collect();

    Ok((running, output, commands))
}

fn started_container(commands: &[String]) -> bool {
    commands.iter().any(|c| c.contains(r#""--detach""#))
}

#[laravel::test]
async fn setup_leaves_a_running_traefik_untouched(_app: Application) -> laravel::Result<()> {
    let (mut server, mut setup) = live_server().await?;

    let (running, output, commands) = run_step(&mut server, &mut setup, |payload| {
        if payload.contains(".State.Status") {
            (0, "running\ttraefik:v3\t2026-01-01T00:00:00Z")
        } else if payload.contains(".Mounts") {
            (0, "/var/lib/openoxide/traefik /etc/traefik\n")
        } else {
            (0, "")
        }
    })
    .await?;

    assert!(running);
    assert!(output.contains("already running"));
    assert!(!started_container(&commands));
    assert!(!commands.iter().any(|c| c.contains(r#""rm""#) || c.contains(r#""tee""#)));
    assert_eq!(server.proxy_status, ProxyStatus::Running);

    Ok(())
}

#[laravel::test]
async fn a_running_traefik_with_the_old_generated_config_is_upgraded(_app: Application) -> laravel::Result<()> {
    let (mut server, mut setup) = live_server().await?;
    let legacy: &'static str = render_legacy_traefik_config(
        server.proxy_acme_email.as_deref(),
        server.proxy_https_enabled,
        server.proxy_http_redirect,
    )
    .leak();

    let (running, _, commands) = run_step(&mut server, &mut setup, |payload| {
        if payload.contains(".State.Status") {
            (0, "running\ttraefik:v3\t2026-01-01T00:00:00Z")
        } else if payload.contains(r#""cat""#) {
            (0, legacy)
        } else {
            (0, "")
        }
    })
    .await?;

    assert!(running);
    assert!(
        commands
            .iter()
            .any(|c| c.contains(r#""tee""#) && c.contains("traefik.yml"))
    );
    assert!(started_container(&commands));

    Ok(())
}

#[laravel::test]
async fn a_sync_without_an_access_log_says_so(_app: Application) -> laravel::Result<()> {
    let (server, _) = live_server().await?;

    let outcome = tokio::select! {
        outcome = collector::sync(&server) => outcome,
        () = host(server.id, |_| (1, "")) => unreachable!(),
    };

    assert!(outcome.unwrap_err().contains("apply the proxy configuration"));

    Ok(())
}

#[laravel::test]
async fn setup_installs_a_missing_traefik(_app: Application) -> laravel::Result<()> {
    let (mut server, mut setup) = live_server().await?;

    let (running, output, commands) = run_step(&mut server, &mut setup, |payload| {
        let missing = payload.contains("inspect") || payload.contains(r#""test""#);
        (i32::from(missing), "")
    })
    .await?;

    assert!(running);
    assert!(output.starts_with("==> Setting up Traefik...\n"));
    assert!(commands.iter().any(|c| c.contains(r#""network","create","openoxide""#)));
    assert!(started_container(&commands));
    assert_eq!(setup.output().await, output);
    assert_eq!(server.proxy_status, ProxyStatus::Running);

    Ok(())
}

#[laravel::test]
async fn a_traefik_failure_is_only_a_warning(_app: Application) -> laravel::Result<()> {
    let (mut server, mut setup) = live_server().await?;

    let (running, output, _) = run_step(&mut server, &mut setup, |payload| {
        if payload.contains(r#""--detach""#) {
            (125, "port is already allocated")
        } else {
            let missing = payload.contains("inspect") || payload.contains(r#""test""#);
            (i32::from(missing && !payload.contains("network")), "")
        }
    })
    .await?;

    assert!(!running);
    assert!(output.contains("Warning") && output.contains("port is already allocated"));
    assert_eq!(setup.status, ServerSetupStatus::Running);
    assert_eq!(server.proxy_status, ProxyStatus::Error);

    Ok(())
}

#[test]
fn the_completion_message_names_the_host_build_or_says_it_was_not_updated() {
    let build = Some("0.1.1+5565edd76811");

    assert_eq!(agent_note(build, true), "agent 0.1.1+5565edd76811 connected");
    assert_eq!(
        agent_note(build, false),
        "agent 0.1.1+5565edd76811 installed, not connected yet"
    );
    assert_eq!(
        agent_note(None, false),
        "host agent not installed or updated, see the log"
    );
}

#[laravel::test]
async fn a_new_server_does_not_redirect_all_http_to_https(_app: Application) -> laravel::Result<()> {
    let (server, _) = live_server().await?;
    let server = Server::find_or_fail(server.id).await?;

    assert!(!server.proxy_http_redirect);
    let config = render_traefik_config(None, server.proxy_https_enabled, server.proxy_http_redirect, false);
    assert!(!config.contains("redirections"));

    Ok(())
}

#[laravel::test]
async fn a_running_traefik_with_the_generated_global_redirect_is_upgraded(_app: Application) -> laravel::Result<()> {
    let (mut server, mut setup) = live_server().await?;
    let redirecting: &'static str = render_traefik_config(None, true, true, false).leak();

    let (running, _, commands) = run_step(&mut server, &mut setup, |payload| {
        if payload.contains(".State.Status") {
            (0, "running\ttraefik:v3\t2026-01-01T00:00:00Z")
        } else if payload.contains(r#""cat""#) {
            (0, redirecting)
        } else {
            (0, "")
        }
    })
    .await?;

    assert!(running);
    let written = commands
        .iter()
        .find(|c| c.contains(r#""tee""#) && c.contains("traefik.yml.tmp"))
        .expect("traefik.yml is rewritten");
    assert!(!written.contains("redirections"));
    assert!(started_container(&commands));

    Ok(())
}

#[laravel::test]
async fn a_running_traefik_that_reads_another_directory_is_replaced(_app: Application) -> laravel::Result<()> {
    let (mut server, mut setup) = live_server().await?;

    let (running, _, commands) = run_step(&mut server, &mut setup, |payload| {
        if payload.contains(".State.Status") {
            (0, "running\ttraefik:v3\t2026-01-01T00:00:00Z")
        } else if payload.contains(".Mounts") {
            (0, "/etc/openoxide/traefik/dynamic /etc/openoxide/traefik/dynamic\n")
        } else {
            (0, "")
        }
    })
    .await?;

    assert!(running);
    assert!(started_container(&commands));

    Ok(())
}

fn long_setup() -> Application {
    app::testing::configure()
        .with_envs([("SSH_SETUP_TIMEOUT_SECS", "900"), ("AGENT_INSTALL_TIMEOUT_SECS", "600")])
        .create()
}

#[laravel::test(app = long_setup)]
async fn the_setup_job_outlasts_its_configured_phases(_app: Application) -> laravel::Result<()> {
    let timeouts = laravel::config().section::<Timeouts>().clone();

    assert_eq!(timeouts.ssh_setup(), Duration::from_secs(900));
    assert_eq!(timeouts.agent_install(), Duration::from_secs(600));
    assert!(timeouts.setup_job() > timeouts.ssh_setup() + timeouts.agent_install());

    Ok(())
}

#[test]
fn traefik_config_declares_the_acme_resolver_whenever_https_is_on() {
    let with_email = render_traefik_config(Some("ops@example.com"), true, true, false);
    assert!(
        with_email.contains("certificatesResolvers:\n  letsencrypt:"),
        "{with_email}"
    );
    assert!(with_email.contains("email: \"ops@example.com\""), "{with_email}");
    assert!(
        with_email.contains("httpChallenge:\n        entryPoint: web"),
        "{with_email}"
    );
    assert!(with_email.contains("redirections:"), "{with_email}");

    let without_email = render_traefik_config(None, true, false, false);
    assert!(without_email.contains("letsencrypt:"), "{without_email}");
    assert!(!without_email.contains("email:"), "{without_email}");
    assert!(!without_email.contains("redirections:"), "{without_email}");

    assert!(!render_traefik_config(Some("ops@example.com"), false, false, false).contains("certificatesResolvers"));
}
