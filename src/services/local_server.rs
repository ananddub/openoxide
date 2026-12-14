use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use laravel::db;
use laravel::model::{create, row, update};

use crate::config::servers::Servers;
use crate::jobs::SetupServer;
use crate::models::{Server, ServerSetup, ServerSetupStatus, SshKey, User};
use crate::services::{agent, public_ip};

/// A setup no worker picks up within this long will not be picked up while the caller watches.
const PICKUP_WAIT: Duration = Duration::from_secs(60);
/// Just past the setup job's own timeout.
const SETUP_WAIT: Duration = Duration::from_secs(9 * 60);

pub async fn ensure(user: &User) -> laravel::Result<()> {
    let config = laravel::config();
    let settings = config.section::<Servers>();
    let configured_host = settings.current_host();
    let host = configured_host.unwrap_or("127.0.0.1");
    let local = Server::user_id.eq(user.id) & Server::is_local.eq(Some(true));

    let mut server = match Server::query().filter(local.clone()).first().await? {
        Some(server) => server,
        None => {
            let servers = Server::query()
                .filter(Server::user_id.eq(user.id))
                .order_by(Server::id.desc())
                .get()
                .await?;
            let hostname = if configured_host.is_none() {
                tokio::fs::read_to_string("/proc/sys/kernel/hostname").await.ok()
            } else {
                None
            };
            let existing = servers
                .iter()
                .find(|server| server.host.eq_ignore_ascii_case(host))
                .or_else(|| {
                    if configured_host.is_some() {
                        return None;
                    }
                    servers.iter().find(|server| {
                        server.host.eq_ignore_ascii_case("localhost")
                            || server.host == "::1"
                            || hostname
                                .as_deref()
                                .is_some_and(|name| server.host.eq_ignore_ascii_case(name.trim()))
                    })
                });

            let result = match existing.cloned() {
                Some(mut server) => update!(server { is_local: Some(true) }).await.map(drop),
                None => {
                    let private_key = read_configured_key(configured_key_path(settings, user.id)).await?;
                    let key = attachable_key(user.id, private_key).await?;
                    create!(Server {
                        user_id: user.id,
                        is_local: Some(true),
                        name: "localhost",
                        host: host,
                        port: settings.current_host_port,
                        username: &settings.current_host_user,
                        ssh_key_id: Some(key.id),
                    })
                    .await
                    .map(drop)
                }
            };
            if let Err(error) = result
                && !db::is_unique_violation(&error)
            {
                return Err(error);
            }
            Server::query().filter(local).first_or_fail().await?
        }
    };

    sync_key(&mut server, settings, host).await?;
    public_ip::ensure_stored(&mut server).await;
    queue_first_setup(user, &mut server).await
}

/// Run by the installer: sets up the owner's local server without a page visit, even before the
/// owner signs up, and queues the setup again for local hosts whose agent never reached the panel.
pub async fn provision() -> laravel::Result<usize> {
    let config = laravel::config();
    let settings = config.section::<Servers>();
    let owner = settings.current_host_owner_id;
    if owner.is_some() && settings.current_host().is_some() {
        User::reserve_owner().await?;
    }
    let mut users: BTreeSet<u64> = Server::query()
        .filter(Server::is_local.eq(Some(true)))
        .get()
        .await?
        .into_iter()
        .map(|server| server.user_id)
        .collect();
    users.extend(owner);

    let mut queued = 0;
    for user_id in users {
        let Some(user) = User::query().filter(User::id.eq(user_id)).first().await? else {
            continue;
        };
        ensure(&user).await?;
        let local = Server::user_id.eq(user.id) & Server::is_local.eq(Some(true));
        let mut server = Server::query().filter(local).first_or_fail().await?;
        let busy = ServerSetup::query()
            .filter(ServerSetup::server_id.eq(server.id))
            .filter(ServerSetup::status.is_in([ServerSetupStatus::Queued, ServerSetupStatus::Running]))
            .exists()
            .await?;
        if server.ssh_key_id.is_some() && server.agent_connected_at.is_none() && !busy {
            queue_setup(&user, &mut server).await?;
            queued += 1;
        }
    }
    Ok(queued)
}

/// The local hosts' setups that are still queued or running.
pub async fn pending_setups() -> laravel::Result<Vec<ServerSetup>> {
    let servers: Vec<u64> = Server::query()
        .filter(Server::is_local.eq(Some(true)))
        .get()
        .await?
        .into_iter()
        .map(|server| server.id)
        .collect();
    ServerSetup::query()
        .filter(ServerSetup::server_id.is_in(servers))
        .filter(ServerSetup::status.is_in([ServerSetupStatus::Queued, ServerSetupStatus::Running]))
        .get()
        .await
}

/// Watches the panel's queue worker run these setups. One that is still unfinished on return either
/// was never picked up or outlived the job's timeout.
pub async fn wait_for_setups(mut setups: Vec<ServerSetup>) -> laravel::Result<Vec<ServerSetup>> {
    let ids: Vec<u64> = setups.iter().map(|setup| setup.id).collect();
    let started = Instant::now();
    loop {
        let finished = setups.iter().all(|setup| setup.status.is_finished());
        let ignored =
            started.elapsed() >= PICKUP_WAIT && setups.iter().all(|setup| setup.status == ServerSetupStatus::Queued);
        if finished || ignored || started.elapsed() >= SETUP_WAIT {
            return Ok(setups);
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        setups = ServerSetup::query()
            .filter(ServerSetup::id.is_in(ids.clone()))
            .get()
            .await?;
    }
}

/// Installs the host agent on the local server once, so deployments, shells and files use the gRPC
/// host from the first visit. A failed run is left for the user to retry.
async fn queue_first_setup(user: &User, server: &mut Server) -> laravel::Result<()> {
    if server.ssh_key_id.is_none() || agent::is_live(server) {
        return Ok(());
    }
    let tried = ServerSetup::query()
        .filter(ServerSetup::server_id.eq(server.id))
        .first()
        .await?
        .is_some();
    if tried {
        return Ok(());
    }
    queue_setup(user, server).await
}

async fn queue_setup(user: &User, server: &mut Server) -> laravel::Result<()> {
    agent::ensure_token(server).await?;
    let setup = create!(ServerSetup {
        server_id: server.id,
        user_id: user.id,
    })
    .await?;
    SetupServer { setup_id: setup.id }.dispatch().await.map(drop)
}

pub async fn repair(server: &mut Server) -> laravel::Result<()> {
    if server.is_local != Some(true) || server.ssh_key_id.is_some() {
        return Ok(());
    }

    *server = Server::find_or_fail(server.id).await?;
    let config = laravel::config();
    let settings = config.section::<Servers>();
    let host = settings.current_host().unwrap_or("127.0.0.1");
    sync_key(server, settings, host).await
}

async fn sync_key(server: &mut Server, settings: &Servers, host: &str) -> laravel::Result<()> {
    let configured_path = configured_key_path(settings, server.user_id);
    if let Some(key_id) = server.ssh_key_id
        && (configured_path.is_none()
            || !SshKey::query()
                .filter(SshKey::id.eq(key_id) & SshKey::user_id.eq(server.user_id) & SshKey::is_local.eq(Some(true)))
                .exists()
                .await?)
    {
        return Ok(());
    }

    let moved = !server.host.eq_ignore_ascii_case(host) || server.port != settings.current_host_port;
    let renamed = server.username != settings.current_host_user;
    let private_key = read_configured_key(configured_path).await?;
    let configured = private_key.is_some();
    let key = attachable_key(server.user_id, private_key).await?;

    // An enrolled host keeps its address, but the login user always follows the installer: sshd may
    // no longer accept the old one.
    if configured && moved && server.agent_token.is_none() {
        update!(server {
            host: host,
            port: settings.current_host_port,
            username: &settings.current_host_user,
            host_fingerprint: None::<String>,
            ssh_key_id: Some(key.id),
        })
        .await?;
    } else if configured && renamed {
        update!(server {
            username: &settings.current_host_user,
            ssh_key_id: Some(key.id),
        })
        .await?;
    } else if server.ssh_key_id != Some(key.id) {
        update!(server {
            ssh_key_id: Some(key.id)
        })
        .await?;
    }
    Ok(())
}

fn configured_key_path(settings: &Servers, user_id: u64) -> Option<&str> {
    if settings.current_host_owner_id != Some(user_id) {
        return None;
    }
    settings.current_host_key.as_deref().filter(|path| !path.is_empty())
}

async fn read_configured_key(path: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(path) = path else {
        return Ok(None);
    };
    match tokio::fs::read_to_string(path).await {
        Ok(key) => Ok(Some(key)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(laravel::Error::msg(format!(
            "Could not read the local SSH key: {error}"
        ))),
    }
}

async fn attachable_key(user_id: u64, configured_key: Option<String>) -> laravel::Result<SshKey> {
    let local_key = SshKey::user_id.eq(user_id) & SshKey::is_local.eq(Some(true));
    let existing = SshKey::query().filter(local_key.clone()).first().await?;

    let use_configured_key = configured_key.is_some();
    let private_key = match configured_key {
        Some(key) => key,
        None => {
            if let Some(key) = &existing {
                return Ok(key.clone());
            }
            os::ssh::generate_keypair("ed25519")
                .map_err(|error| laravel::Error::msg(format!("Could not generate the local SSH key: {error}")))?
                .0
        }
    };

    let (public_key, fingerprint) = os::ssh::inspect_keypair(&private_key, "")
        .map_err(|error| laravel::Error::msg(format!("Invalid local SSH key: {error}")))?;
    if let Some(key) = existing
        && key.fingerprint.as_deref() == Some(&fingerprint)
    {
        return Ok(key);
    }

    let rows = row!([SshKey {
        user_id: user_id,
        is_local: Some(true),
        name: "Local host SSH",
        public_key: &public_key,
        private_key_encrypted: &private_key,
        fingerprint: Some(fingerprint),
    }]);
    if use_configured_key {
        SshKey::upsert(
            rows,
            (SshKey::user_id, SshKey::is_local),
            (SshKey::public_key, SshKey::private_key_encrypted, SshKey::fingerprint),
        )
        .await?;
    } else {
        SshKey::upsert(rows, (SshKey::user_id, SshKey::is_local), [SshKey::name]).await?;
    }
    SshKey::query().filter(local_key).first_or_fail().await
}
