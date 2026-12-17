//! What the Docker installer relies on: a local host that dials back over loopback and is set up without page visits.

use app::jobs::SetupServer;
use app::models::{Server, ServerSetup, ServerSetupStatus, SshKey, User};
use app::services::{agent::releases, local_server, ssh};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use os::exec::CommandExecutor;

fn app_behind_nat() -> Application {
    app::testing::configure()
        .with_envs([
            ("OPENOXIDE_PUBLIC_URL", "http://203.0.113.10:8000"),
            ("OPENOXIDE_TUNNEL_LISTEN", "0.0.0.0:7443"),
            ("OPENOXIDE_TUNNEL_PORT", "17443"),
        ])
        .create()
}

fn app_as_installed() -> Application {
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
            ("OPENOXIDE_CURRENT_HOST_OWNER_ID", "1"),
            ("OPENOXIDE_CURRENT_HOST_KEY", key.path().to_str().unwrap()),
        ])
        .create()
}

#[laravel::test(app = app_behind_nat)]
async fn only_the_panel_machine_dials_the_tunnel_over_loopback(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let local = create!(Server {
        user_id: user.id,
        name: "localhost",
        host: "host.docker.internal",
    })
    .await?;
    let remote = create!(Server {
        user_id: user.id,
        name: "remote",
        host: "198.51.100.7",
    })
    .await?;

    assert_eq!(releases::tunnel_address_for(&local).as_deref(), Some("127.0.0.1:17443"));
    assert_eq!(
        releases::tunnel_address_for(&remote).as_deref(),
        Some("203.0.113.10:17443")
    );
    Ok(())
}

#[laravel::test(app = app_as_installed)]
async fn the_installer_sets_up_the_owners_host_and_retries_until_it_connects(_app: Application) -> laravel::Result<()> {
    let queue = queue::fake();

    // The first run creates the server, which queues its setup on the way.
    local_server::provision().await?;
    let mut server = Server::query().first_or_fail().await?;
    queue.assert_pushed_times::<SetupServer>(1);
    assert_eq!(local_server::provision().await?, 0, "a setup is already queued");

    let mut setup = ServerSetup::query().first_or_fail().await?;
    update!(setup {
        status: ServerSetupStatus::Succeeded,
    })
    .await?;
    assert_eq!(local_server::provision().await?, 1, "the host never connected");
    queue.assert_pushed_times::<SetupServer>(2);

    update!(ServerSetup::query().filter(ServerSetup::server_id.eq(server.id)) {
        status: ServerSetupStatus::Succeeded,
    })
    .await?;
    update!(server {
        agent_connected_at: Some(laravel::now()),
    })
    .await?;
    assert_eq!(local_server::provision().await?, 0);
    Ok(())
}

#[laravel::test(app = app_as_installed)]
async fn the_first_account_takes_over_the_host_set_up_at_install(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    local_server::provision().await?;
    assert_eq!(local_server::pending_setups().await?.len(), 1);
    app.get("/register").await.assert_ok();

    let registered = app
        .post("/register")
        .json(serde_json::json!({
            "name": "First",
            "email": "first@example.com",
            "password": "password123",
            "password_confirmation": "password123",
        }))
        .await;
    registered.assert_redirect_to("/projects");
    let owner = User::query().first_or_fail().await?;
    assert_eq!((owner.id, owner.email.as_str()), (1, "first@example.com"));
    assert_eq!(User::query().count().await?, 1);
    assert!(owner.is_panel_admin().await?);

    app.get("/servers")
        .with_cookies_from(&registered)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("servers.0.name", "localhost");
    assert_eq!(Server::query().count().await?, 1);
    queue.assert_pushed_times::<SetupServer>(1);

    app.get("/register").await.assert_redirect_to("/login");
    app.post("/login")
        .json(serde_json::json!({ "email": "first@example.com", "password": "password123" }))
        .await
        .assert_redirect_to("/projects");
    Ok(())
}

#[laravel::test(app = app_as_installed)]
async fn provisioning_an_existing_panel_reserves_no_owner(_app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    User::factory().create().await?;

    local_server::provision().await?;

    assert_eq!(User::query().count().await?, 1);
    Ok(())
}

fn reverb_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "test-app"),
            ("REVERB_APP_KEY", "runtime-key"),
            ("REVERB_APP_SECRET", "test-secret"),
        ])
        .create()
}

#[laravel::test(app = reverb_app)]
async fn pages_share_the_installs_reverb_key(app: Application) -> laravel::Result<()> {
    create!(User {
        name: "Owner",
        email: "owner@example.com",
        password: "password123",
    })
    .await?;
    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("reverbKey", "runtime-key");
    Ok(())
}

fn app_with_sudo_user() -> Application {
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
            ("OPENOXIDE_CURRENT_HOST_USER", "ubuntu"),
            ("OPENOXIDE_CURRENT_HOST_OWNER_ID", "1"),
            ("OPENOXIDE_CURRENT_HOST_KEY", key.path().to_str().unwrap()),
        ])
        .create()
}

#[laravel::test(app = app_with_sudo_user)]
async fn an_enrolled_local_host_follows_the_installers_login_user(_app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let owner = User::factory().create().await?;
    let mut server = create!(Server {
        user_id: owner.id,
        is_local: Some(true),
        name: "localhost",
        host: "host.docker.internal",
        username: "root",
    })
    .await?;
    update!(server {
        agent_token: Some("enrolled"),
        host_fingerprint: Some("SHA256:pinned"),
    })
    .await?;

    local_server::provision().await?;

    let saved = Server::find_or_fail(server.id).await?;
    assert_eq!(saved.username, "ubuntu");
    assert_eq!(saved.host_fingerprint.as_deref(), Some("SHA256:pinned"));
    assert!(saved.ssh_key_id.is_some());
    Ok(())
}

#[laravel::test]
async fn only_non_root_logins_run_ssh_commands_through_sudo(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let (private_key, _) = os::ssh::generate_keypair("ed25519").unwrap();
    let key = create!(SshKey {
        user_id: user.id,
        name: "key",
        public_key: "ssh-ed25519 AAAA",
        private_key_encrypted: private_key.as_str(),
        fingerprint: "SHA256:x",
    })
    .await?;

    for (username, sudo) in [("root", false), ("ubuntu", true), ("ec2-user", true)] {
        let server = create!(Server {
            user_id: user.id,
            name: username,
            host: "198.51.100.7",
            username: username,
            host_fingerprint: Some("SHA256:pinned"),
        })
        .await?;
        let CommandExecutor::Remote(remote) = ssh::remote_executor_for(&server, &key).await.unwrap() else {
            panic!("expected an SSH executor");
        };
        assert_eq!(remote.uses_sudo(), sudo, "{username}");
    }
    Ok(())
}
