use app::config::servers::Servers;
use app::jobs::SetupServer;
use app::models::{AgentStatus, Project, Server, ServerMetric, Service, ServiceKind, SshKey, User};
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;

#[laravel::test]
async fn servers_page_registers_one_local_server_per_user(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let config = app.config();
    let settings = config.section::<Servers>();
    let host = settings
        .current_host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty());

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Servers")
        .has_count("servers", 1)
        .equals("servers.0.is_local", true)
        .equals("servers.0.host", host.unwrap_or("127.0.0.1"));

    let server = Server::query()
        .filter(Server::user_id.eq(owner.id) & Server::is_local.eq(Some(true)))
        .first_or_fail()
        .await?;

    app.patch(format!("/servers/{}", server.id))
        .acting_as(&owner)
        .form([
            ("name", "Panel host"),
            ("host", "203.0.113.5"),
            ("port", "22"),
            ("username", "root"),
        ])
        .await
        .assert_redirect_to("/servers");

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("servers", 1)
        .equals("servers.0.id", server.id)
        .equals("servers.0.name", "Panel host")
        .equals("servers.0.host", &server.host);

    app.get("/servers")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("servers", 1)
        .equals("servers.0.user_id", other.id)
        .equals("servers.0.is_local", true);

    app.delete(format!("/servers/{}", server.id))
        .acting_as(&owner)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn servers_page_reuses_an_existing_local_host_record(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let config = app.config();
    let host = config
        .section::<Servers>()
        .current_host
        .as_deref()
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .unwrap_or("localhost");
    let server = create!(Server {
        user_id: owner.id,
        name: "Existing host",
        host: host,
        port: 2222,
    })
    .await?;

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("servers", 1)
        .equals("servers.0.id", server.id)
        .equals("servers.0.name", "Existing host")
        .equals("servers.0.port", 2222)
        .equals("servers.0.is_local", true);

    Ok(())
}

#[laravel::test]
async fn servers_page_repairs_a_local_server_and_reuses_its_ed25519_key(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let mut server = create!(Server {
        user_id: owner.id,
        is_local: Some(true),
        name: "Existing local server",
        host: "127.0.0.1",
    })
    .await?;
    assert_eq!(server.ssh_key_id, None);

    app.get("/servers").acting_as(&owner).await.assert_ok();

    server = Server::find_or_fail(server.id).await?;
    let key = SshKey::find_or_fail(server.ssh_key_id.expect("Local SSH key should be attached")).await?;
    assert_eq!(key.user_id, owner.id);
    assert_eq!(key.is_local, Some(true));
    assert!(key.public_key.starts_with("ssh-ed25519 "));

    laravel::model::update!(server {
        ssh_key_id: None::<u64>
    })
    .await?;
    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("servers.0.ssh_key_id", key.id);

    app.get("/ssh-keys")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("keys", 0);

    Ok(())
}

#[laravel::test]
async fn testing_a_local_server_repairs_its_key_without_visiting_the_list(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let server = create!(Server {
        user_id: owner.id,
        is_local: Some(true),
        name: "Existing local server",
        host: "127.0.0.1",
        transport: app::models::ServerTransport::Agent,
    })
    .await?;

    app.post(format!("/servers/{}/test", server.id))
        .acting_as(&owner)
        .await
        .assert_redirect_to("/servers");

    assert!(Server::find_or_fail(server.id).await?.ssh_key_id.is_some());
    Ok(())
}

#[laravel::test]
async fn servers_page_shows_the_latest_usage_of_connected_agents_only(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    app.get("/servers").acting_as(&owner).await.assert_ok();
    let mut server = Server::query()
        .filter(Server::user_id.eq(owner.id))
        .first_or_fail()
        .await?;
    for (cpu_percent, mem_used) in [(90.0, 900), (12.5, 250)] {
        create!(ServerMetric {
            server_id: server.id,
            cpu_percent: cpu_percent,
            mem_used: mem_used,
            mem_total: 1000,
            disk_used: 1,
            disk_total: 2,
            load1: 0.1,
            recorded_at: app::services::agent::seconds_ago(3_600),
        })
        .await?;
    }

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("servers.0.cpu_percent", None::<f64>)
        .equals("servers.0.memory_percent", None::<f64>);

    laravel::model::update!(server {
        agent_status: AgentStatus::Connected,
        last_heartbeat_at: Some(laravel::now()),
    })
    .await?;

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("servers.0.cpu_percent", 12.5)
        .equals("servers.0.memory_percent", 25.0)
        .equals("servers.0.mem_used", 250)
        .equals("servers.0.mem_total", 1000);

    Ok(())
}

#[laravel::test]
async fn servers_page_shows_fresh_samples_of_servers_reached_over_ssh(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    app.get("/servers").acting_as(&owner).await.assert_ok();
    let server = Server::query()
        .filter(Server::user_id.eq(owner.id))
        .first_or_fail()
        .await?;
    create!(ServerMetric {
        server_id: server.id,
        cpu_percent: 40.0,
        mem_used: 3_100,
        mem_total: 8_000,
        disk_used: 0,
        disk_total: 0,
        load1: 0.1,
        recorded_at: laravel::now(),
    })
    .await?;

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("servers.0.cpu_percent", 40.0)
        .equals("servers.0.mem_used", 3_100)
        .equals("servers.0.mem_total", 8_000);

    Ok(())
}

fn app_with_local_ssh() -> Application {
    static KEY: std::sync::OnceLock<tempfile::NamedTempFile> = std::sync::OnceLock::new();
    let key = KEY.get_or_init(|| {
        let file = tempfile::NamedTempFile::new().unwrap();
        let (private_key, _) = os::ssh::generate_keypair("ed25519").unwrap();
        std::fs::write(file.path(), private_key).unwrap();
        file
    });

    app::testing::configure()
        .with_envs([
            ("OPENOXIDE_CURRENT_HOST", "host.docker.internal"),
            ("OPENOXIDE_CURRENT_HOST_PORT", "2222"),
            ("OPENOXIDE_CURRENT_HOST_USER", "operator"),
            ("OPENOXIDE_CURRENT_HOST_OWNER_ID", "1"),
            ("OPENOXIDE_CURRENT_HOST_KEY", key.path().to_str().unwrap()),
        ])
        .create()
}

#[laravel::test(app = app_with_local_ssh)]
async fn servers_page_attaches_the_internal_key_only_to_the_configured_owner(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let previous = create!(Server {
        user_id: owner.id,
        is_local: Some(true),
        name: "My server",
        host: "127.0.0.1",
    })
    .await?;

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("sshKeys", 0)
        .equals("servers.0.id", previous.id)
        .equals("servers.0.name", "My server")
        .equals("servers.0.host", "host.docker.internal")
        .equals("servers.0.username", "operator")
        .equals("servers.0.port", 2222);

    let connected = Server::find_or_fail(previous.id).await?;
    let key_id = connected.ssh_key_id.expect("internal SSH key should be attached");
    let key = SshKey::find_or_fail(key_id).await?;
    assert_eq!(key.user_id, owner.id);
    assert_eq!(key.is_local, Some(true));

    app.get("/servers")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("servers.0.ssh_key_id", key_id);

    app.get("/servers")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_inertia()
        .has_count("servers", 1);

    let other_server = Server::query()
        .filter(Server::user_id.eq(other.id))
        .first_or_fail()
        .await?;
    let other_key =
        SshKey::find_or_fail(other_server.ssh_key_id.expect("Other user should have a generated key")).await?;
    assert_eq!(other_key.user_id, other.id);
    assert_ne!(other_key.fingerprint, key.fingerprint);

    Ok(())
}

#[laravel::test]
async fn user_can_manage_servers(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Server Owner",
        email: "servers@example.com",
        password: "password123",
    })
    .await?;

    let other = create!(User {
        name: "Other User",
        email: "other-servers@example.com",
        password: "password123",
    })
    .await?;

    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "server-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");

    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first()
        .await?
        .expect("ssh key should exist");

    app.get("/servers").acting_as(&user).await.assert_ok();

    app.post("/servers")
        .acting_as(&user)
        .form([
            ("name", "prod-node-1"),
            ("host", "10.0.0.5"),
            ("port", "22"),
            ("username", "root"),
            ("ssh_key_id", &key.id.to_string()),
        ])
        .await
        .assert_redirect_to("/servers");

    let server = Server::query()
        .filter(Server::user_id.eq(user.id) & Server::is_local.is_null())
        .first()
        .await?
        .expect("server should exist");

    assert_eq!(server.name, "prod-node-1");
    assert_eq!(server.host, "10.0.0.5");

    app.patch(format!("/servers/{}", server.id))
        .acting_as(&user)
        .form([
            ("name", "prod-node-updated"),
            ("host", "10.0.0.6"),
            ("port", "2222"),
            ("username", "ubuntu"),
            ("ssh_key_id", &key.id.to_string()),
        ])
        .await
        .assert_redirect_to("/servers");

    let updated = Server::find(server.id).await?.unwrap();
    assert_eq!(updated.name, "prod-node-updated");
    assert_eq!(updated.host, "10.0.0.6");
    assert_eq!(updated.port, 2222);
    assert_eq!(updated.username, "ubuntu");

    app.delete(format!("/servers/{}", server.id))
        .acting_as(&other)
        .await
        .assert_forbidden();

    app.delete(format!("/servers/{}", server.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/servers");

    assert!(Server::find(server.id).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn only_posting_starts_a_server_setup(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let key = create!(SshKey {
        user_id: owner.id,
        name: "key",
        public_key: "ssh-ed25519 AAAA",
        private_key_encrypted: "private",
        fingerprint: "SHA256:x",
    })
    .await?;
    let server = create!(Server {
        user_id: owner.id,
        ssh_key_id: Some(key.id),
        name: "box",
        host: "box.example.com",
    })
    .await?;
    let queue = queue::fake();

    app.get(format!("/servers/{}/setup/stream", server.id))
        .acting_as(&owner)
        .await
        .assert_ok();
    queue.assert_nothing_pushed();

    for _ in 0..2 {
        app.post(format!("/servers/{}/setup", server.id))
            .acting_as(&owner)
            .await
            .assert_status(202)
            .assert_json_path("status", "queued");
    }
    queue.assert_pushed_times::<SetupServer>(1);
    app.assert_database_count("server_setups", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_host_takes_the_users_own_key_and_nothing_in_use_can_be_deleted(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/servers").acting_as(&user).await.assert_ok();
    let host = Server::query()
        .filter(Server::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let form = [
        ("name", "localhost"),
        ("host", "ignored"),
        ("port", "2222"),
        ("username", "root"),
    ];

    app.patch(format!("/servers/{}", host.id))
        .acting_as(&user)
        .form(form)
        .await
        .assert_invalid(&["ssh_key_id"]);

    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "mine"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");
    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id) & SshKey::is_local.is_null())
        .first_or_fail()
        .await?;
    app.patch(format!("/servers/{}", host.id))
        .acting_as(&user)
        .form([
            ("name", "localhost"),
            ("host", "ignored"),
            ("port", "2222"),
            ("username", "deploy"),
            ("ssh_key_id", &key.id.to_string()),
        ])
        .await
        .assert_redirect_to("/servers");
    let saved = Server::find_or_fail(host.id).await?;
    assert_eq!(
        (saved.ssh_key_id, saved.port, saved.username.as_str(), saved.host),
        (Some(key.id), 2222, "deploy", host.host)
    );

    app.delete(format!("/ssh-keys/{}", key.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/ssh-keys");
    assert!(SshKey::find(key.id).await?.is_some());

    let server = create!(Server {
        user_id: user.id,
        name: "busy",
        host: "10.0.0.9",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "p",
        slug: "p",
    })
    .await?;
    create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
        kind: ServiceKind::App,
    })
    .await?;
    app.delete(format!("/servers/{}", server.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/servers");
    assert!(Server::find(server.id).await?.is_some());

    Ok(())
}
