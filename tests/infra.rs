use app::models::{
    AgentCommand, AgentCommandStatus, AgentStatus, AuditLog, ProxyStatus, Server, ServerTransport, User,
};
use app::services::agent::types::render_traefik_config;
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

struct Fixture {
    owner: User,
    other: User,
    server: Server,
}

async fn fixture(tag: &str, live: bool) -> laravel::Result<Fixture> {
    let owner = create!(User {
        name: "Owner",
        email: format!("{tag}-owner@example.com"),
        password: "password123",
    })
    .await?;
    let other = create!(User {
        name: "Other",
        email: format!("{tag}-other@example.com"),
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: owner.id,
        name: format!("{tag}-node"),
        host: "10.0.0.10",
    })
    .await?;

    if live {
        update!(server {
            agent_status: AgentStatus::Connected,
            agent_connected_at: Some(laravel::now()),
            last_heartbeat_at: Some(laravel::now()),
            agent_version: Some("0.1.0"),
            agent_arch: Some("x86_64"),
        })
        .await?;
    }

    Ok(Fixture { owner, other, server })
}

#[laravel::test]
async fn infra_page_lists_only_owners_servers_and_selects_requested_server(app: Application) -> laravel::Result<()> {
    let f = fixture("page", false).await?;
    let second = create!(Server {
        user_id: f.owner.id,
        name: "second-node",
        host: "10.0.0.11",
    })
    .await?;
    create!(Server {
        user_id: f.other.id,
        name: "other-node",
        host: "10.0.0.12",
    })
    .await?;

    app.get("/infra").await.assert_redirect();

    let page = app
        .get(format!("/infra?server={}", second.id))
        .acting_as(&f.owner)
        .await;
    page.assert_ok();
    page.assert_inertia()
        .component("Infra")
        .equals("selectedServerId", second.id)
        .has_count("servers", 2);

    Ok(())
}

#[laravel::test]
async fn infra_config_and_policy_checks_work(app: Application) -> laravel::Result<()> {
    let f = fixture("policy", false).await?;

    app.get(format!("/infra/servers/{}/status", f.server.id))
        .acting_as(&f.other)
        .await
        .assert_forbidden();

    app.get(format!("/infra/servers/{}/status", f.server.id))
        .acting_as(&f.owner)
        .await
        .assert_unprocessable();

    app.patch(format!("/infra/servers/{}/config", f.server.id))
        .acting_as(&f.other)
        .json(json!({
            "acme_email": "hacker@example.com",
            "https_enabled": true,
            "http_redirect": true,
        }))
        .await
        .assert_forbidden();

    app.patch(format!("/infra/servers/{}/config", f.server.id))
        .acting_as(&f.owner)
        .json(json!({
            "acme_email": "ops@example.com",
            "https_enabled": true,
            "http_redirect": false,
            "config_yml": "api:\n  dashboard: false\n",
        }))
        .await
        .assert_redirect();

    let reloaded = Server::find(f.server.id).await?.expect("server");
    assert_eq!(reloaded.proxy_acme_email.as_deref(), Some("ops@example.com"));
    assert!(reloaded.proxy_https_enabled);
    assert!(!reloaded.proxy_http_redirect);
    assert_eq!(reloaded.proxy_config_yml.as_deref(), Some("api:\n  dashboard: false"));
    assert_eq!(reloaded.proxy_status, ProxyStatus::NotInstalled);

    let audit = AuditLog::query()
        .filter(AuditLog::action.eq("infra.proxy_config_updated"))
        .first()
        .await?;
    assert!(audit.is_some());

    app.patch(format!("/infra/servers/{}/config", f.server.id))
        .acting_as(&f.owner)
        .json(json!({ "acme_email": "new@example.com" }))
        .await
        .assert_redirect();
    let partial = Server::find_or_fail(f.server.id).await?;
    assert_eq!(partial.proxy_acme_email.as_deref(), Some("new@example.com"));
    assert_eq!(partial.proxy_config_yml, reloaded.proxy_config_yml);
    assert_eq!(partial.proxy_http_redirect, reloaded.proxy_http_redirect);

    Ok(())
}

#[laravel::test]
async fn infra_lifecycle_and_logs_enforce_authorization_and_dispatch_commands(app: Application) -> laravel::Result<()> {
    let f = fixture("logs", true).await?;

    app.post(format!("/infra/servers/{}/start", f.server.id))
        .acting_as(&f.other)
        .await
        .assert_forbidden();

    app.post(format!("/infra/servers/{}/apply", f.server.id))
        .acting_as(&f.other)
        .json(json!({
            "acme_email": "ops@example.com",
            "https_enabled": true,
            "http_redirect": true,
        }))
        .await
        .assert_forbidden();

    app.get(format!("/infra/servers/{}/logs", f.server.id))
        .acting_as(&f.other)
        .await
        .assert_forbidden();

    let offline = fixture("logs-offline", false).await?;
    app.get(format!("/infra/servers/{}/logs", offline.server.id))
        .acting_as(&offline.owner)
        .await
        .assert_ok();

    // A live host streams `docker logs` through the exec mailbox when this process holds no link.
    let (tx, _rx) = tokio::sync::mpsc::channel(8);
    let (streamed, ()) = tokio::join!(
        app::services::proxy::stream_logs(&f.server, 200, tx),
        answer_next_command(f.server.id)
    );
    streamed.expect("logs stream");

    let saved = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(f.server.id))
        .first()
        .await?
        .expect("exec row");
    assert_eq!(saved.kind, "exec");
    assert!(saved.payload.contains("\"logs\"") && saved.payload.contains("openoxide-traefik"));

    Ok(())
}

#[laravel::test]
async fn infra_traefik_files_enforce_authorization_and_path_safety(app: Application) -> laravel::Result<()> {
    let f = fixture("files", false).await?;

    app.get(format!("/infra/servers/{}/files", f.server.id))
        .acting_as(&f.other)
        .await
        .assert_forbidden();

    app.get(format!("/infra/servers/{}/files/content?path=traefik.yml", f.server.id))
        .acting_as(&f.other)
        .await
        .assert_forbidden();

    app.put(format!("/infra/servers/{}/files/content", f.server.id))
        .acting_as(&f.other)
        .json(json!({ "path": "dynamic/app.yml", "content": "http: {}" }))
        .await
        .assert_forbidden();

    app.get(format!(
        "/infra/servers/{}/files/content?path=../etc/passwd",
        f.server.id
    ))
    .acting_as(&f.owner)
    .await
    .assert_unprocessable();

    app.put(format!("/infra/servers/{}/files/content", f.server.id))
        .acting_as(&f.owner)
        .json(json!({ "path": "acme.json", "content": "{}" }))
        .await
        .assert_unprocessable();

    for path in ["acme.json", "certs/site.key", "certs/site.pem"] {
        app.get(format!("/infra/servers/{}/files/content?path={path}", f.server.id))
            .acting_as(&f.owner)
            .await
            .assert_unprocessable()
            .assert_see("Private key files are not accessible.");
    }

    app.put(format!("/infra/servers/{}/files/content", f.server.id))
        .acting_as(&f.owner)
        .json(json!({ "path": "dynamic/app.yml", "content": "http: [unclosed" }))
        .await
        .assert_unprocessable()
        .assert_see("Invalid YAML");

    Ok(())
}

#[test]
fn traefik_logs_are_readable_but_read_only_and_keys_stay_private() {
    use app::services::proxy::sanitize_traefik_path;

    assert_eq!(
        sanitize_traefik_path("logs/access.log", false),
        Ok(("logs/access.log".to_string(), true))
    );
    assert!(sanitize_traefik_path("logs/access.log", true).is_err());
    for path in ["acme.json", "certs/site.key", "certs/site.pem"] {
        assert!(sanitize_traefik_path(path, false).is_err(), "{path}");
    }
}

#[laravel::test]
async fn infra_traefik_folders_enforce_authorization_path_safety_and_duplicates(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture("folders", true).await?;
    let url = format!("/infra/servers/{}/files/directories", f.server.id);

    app.post(&url)
        .acting_as(&f.other)
        .json(json!({ "path": "dynamic/apps" }))
        .await
        .assert_forbidden();

    for path in ["../etc", "dynamic/.hidden", "dynamic/a/b"] {
        app.post(&url)
            .acting_as(&f.owner)
            .json(json!({ "path": path }))
            .await
            .assert_unprocessable();
    }

    // The stand-in host answers `test -e` with success, so the folder is already there.
    tokio::select! {
        response = async { app.post(&url).acting_as(&f.owner).json(json!({ "path": "dynamic/apps" })).await } => {
            response.assert_unprocessable().assert_see("dynamic/apps already exists.");
        }
        () = answer_commands(f.server.id) => {}
    }

    Ok(())
}

#[laravel::test]
async fn saving_traefik_yml_keeps_a_backup_and_survives_the_next_apply(app: Application) -> laravel::Result<()> {
    let f = fixture("persist", true).await?;
    let url = format!("/infra/servers/{}/files/content", f.server.id);
    let content = "api: {}\n{{ if true }}";

    tokio::select! {
        response = async {
            app.put(&url)
                .acting_as(&f.owner)
                .json(json!({ "path": "traefik.yml", "content": content, "skip_validation": true }))
                .await
        } => { response.assert_ok(); }
        () = answer_commands(f.server.id) => {}
    }

    let commands = AgentCommand::query()
        .filter(AgentCommand::server_id.eq(f.server.id))
        .order_by(AgentCommand::id.asc())
        .get()
        .await?;
    assert!(commands.iter().any(|c| c.payload.contains("traefik.yml.bak")));
    assert!(commands.last().is_some_and(|c| c.payload.contains("\"mv\"")));

    let mut server = Server::find(f.server.id).await?.expect("server");
    assert_eq!(server.proxy_config_yml.as_deref(), Some(content));

    // Pinned to an agent that is gone, so apply stops after storing its settings.
    update!(server {
        transport: ServerTransport::Agent,
        agent_status: AgentStatus::Disconnected,
    })
    .await?;
    app.post(format!("/infra/servers/{}/apply", server.id))
        .acting_as(&f.owner)
        .json(json!({ "https_enabled": true, "http_redirect": true }))
        .await
        .assert_redirect();

    let reloaded = Server::find(server.id).await?.expect("server");
    assert_eq!(reloaded.proxy_config_yml.as_deref(), Some(content));
    assert!(reloaded.proxy_http_redirect);

    app.post(format!("/infra/servers/{}/apply", server.id))
        .acting_as(&f.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    assert!(!Server::find_or_fail(server.id).await?.proxy_http_redirect);

    Ok(())
}

async fn answer_commands(server_id: u64) {
    loop {
        answer_next_command(server_id).await;
    }
}

/// Stands in for the web process that owns the host link: completes the next queued command.
async fn answer_next_command(server_id: u64) {
    loop {
        let pending = AgentCommand::query()
            .filter(AgentCommand::server_id.eq(server_id))
            .filter(AgentCommand::status.eq(AgentCommandStatus::Pending))
            .first()
            .await
            .unwrap();
        if let Some(mut command) = pending {
            let log_path = LogKind::AgentCommand.path(command.id);
            log_files::write(&log_path, "log line\n").await.unwrap();
            update!(command {
                status: AgentCommandStatus::Succeeded,
                exit_code: Some(0),
                log_path: Some(log_path.as_str()),
                finished_at: Some(laravel::now()),
            })
            .await
            .unwrap();
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

#[laravel::test]
async fn infra_file_delete_enforces_authorization_and_path_safety(app: Application) -> laravel::Result<()> {
    let f = fixture("delete", false).await?;
    let url = |path: &str| format!("/infra/servers/{}/files/content?path={path}", f.server.id);

    app.delete(url("dynamic/app.yml"))
        .acting_as(&f.other)
        .await
        .assert_forbidden();

    for path in [
        "traefik.yml",
        "../etc/passwd",
        "..%2F..%2Fetc%2Fpasswd.yml",
        "..%5Cpasswd.yml",
        "%252e%252e/x.yml",
        "acme.json",
        "logs/access.log",
    ] {
        app.delete(url(path)).acting_as(&f.owner).await.assert_unprocessable();
    }
    Ok(())
}

#[test]
fn encoded_traversal_is_rejected_like_plain_traversal() {
    use app::services::proxy::sanitize_traefik_path;

    for path in [
        "../../x.yml",
        "..%2F..%2Fx.yml",
        "..%2f..%2fx.yml",
        "dynamic/..%2Fx.yml",
        "..%5Cx.yml",
        "a%00.yml",
        "%252e%252e/x.yml",
    ] {
        assert!(sanitize_traefik_path(path, false).is_err(), "{path}");
    }
    assert_eq!(
        sanitize_traefik_path("dynamic%2Fapp.yml", true),
        Ok(("dynamic/app.yml".to_string(), false))
    );
}

#[laravel::test]
async fn default_traefik_config_adds_the_swarm_provider_only_for_swarm_managers(
    app: Application,
) -> laravel::Result<()> {
    let f = fixture("traefik-swarm", false).await?;
    let (email, https, redirect) = (f.server.proxy_acme_email.clone(), f.server.proxy_https_enabled, false);
    let plain = render_traefik_config(email.as_deref(), https, redirect, false);
    let with_swarm = render_traefik_config(email.as_deref(), https, redirect, true);
    assert_ne!(plain, with_swarm);

    let page = app
        .get(format!("/infra?server={}", f.server.id))
        .acting_as(&f.owner)
        .await;
    page.assert_ok();
    page.assert_inertia().equals("defaultConfigYml", plain.clone());

    let mut server = f.server;
    update!(server {
        swarm_role: Some("manager")
    })
    .await?;
    assert_eq!(server.proxy_runtime(), app::models::ProxyMode::Container);

    let page = app
        .get(format!("/infra?server={}", server.id))
        .acting_as(&f.owner)
        .await;
    page.assert_ok();
    page.assert_inertia().equals("defaultConfigYml", with_swarm);

    Ok(())
}
