use app::models::{AgentModule, AgentRelease, AgentStatus, Server, User};
use app::services::agent::{self, releases};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

#[laravel::test]
async fn publishing_stores_the_host_binary_and_modules_with_their_hashes(_app: Application) -> laravel::Result<()> {
    assert!(releases::latest_for("x86_64").await?.is_none());

    let release = releases::publish_release("9.9.9", "x86_64", b"\x7fELF-host".to_vec()).await?;
    let version = releases::version_label("9.9.9", &release.sha256);
    assert_eq!(release.storage_path, format!("agent/x86_64/{version}/openoxide-host"));
    assert_eq!(release.sha256, releases::hex_digest(b"\x7fELF-host"));
    assert_eq!(releases::latest_for("x86_64").await?.unwrap().version, version);
    assert!(releases::latest_for("aarch64").await?.is_none());

    let module = releases::publish_module("monitor", "9.9.9", b"\0asm\x01\0\0\0".to_vec()).await?;
    assert_eq!(
        module.storage_path,
        format!("agent/modules/monitor/{}.wasm", module.version)
    );
    assert_eq!(AgentModule::query().get().await?.len(), 1);
    assert_eq!(AgentRelease::query().get().await?.len(), 1);

    // The local disk is the real storage dir, so leave nothing behind.
    let disk = laravel::storage::disk(&release.disk)?;
    disk.delete(&release.storage_path).await?;
    disk.delete(&module.storage_path).await?;
    Ok(())
}

#[laravel::test]
async fn host_tokens_authenticate_only_with_the_exact_secret(_app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Token Owner",
        email: "token-owner@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "token-node",
        host: "10.0.0.7",
    })
    .await?;
    agent::ensure_token(&mut server).await?;

    let token = agent::bearer_token(&server).unwrap();
    assert_eq!(agent::authenticate_token(&token).await.map(|s| s.id), Some(server.id));
    assert!(agent::authenticate_token(&format!("{token}x")).await.is_none());
    assert!(
        agent::authenticate_token(&format!("{}.guess", server.id))
            .await
            .is_none()
    );
    assert!(agent::authenticate_token("not-a-token").await.is_none());
    Ok(())
}

#[laravel::test]
async fn a_changed_build_is_published_under_the_same_crate_version(_app: Application) -> laravel::Result<()> {
    let root = tempfile::tempdir()?;
    let staged = root.path().join("storage/app/agent/x86_64");
    let modules = root.path().join("storage/app/agent/modules");
    std::fs::create_dir_all(&staged)?;
    std::fs::create_dir_all(&modules)?;
    std::fs::write(staged.join("VERSION"), "9.9.7\n")?;
    let stage = |host: &[u8], module: &[u8]| -> std::io::Result<()> {
        std::fs::write(staged.join("openoxide-host"), host)?;
        std::fs::write(modules.join("monitor.wasm"), module)
    };

    stage(b"host one", b"\0asm one")?;
    let first = releases::publish_staged(root.path(), "x86_64")
        .await?
        .expect("published");
    assert!(releases::publish_staged(root.path(), "x86_64").await?.is_none());

    stage(b"host two", b"\0asm two")?;
    let second = releases::publish_staged(root.path(), "x86_64")
        .await?
        .expect("published");
    assert_ne!(first.version, second.version);
    assert_eq!(releases::latest_for("x86_64").await?.unwrap().id, second.id);
    let latest_module = releases::latest_module("monitor").await?.unwrap();
    assert_eq!(latest_module.sha256, releases::hex_digest(b"\0asm two"));

    // A stale staging directory does not downgrade; an explicit publish of the old build does.
    stage(b"host one", b"\0asm one")?;
    assert!(releases::publish_staged(root.path(), "x86_64").await?.is_none());
    assert_eq!(releases::latest_for("x86_64").await?.unwrap().id, second.id);
    let again = releases::publish_release("9.9.7", "x86_64", b"host one".to_vec()).await?;
    assert_eq!(releases::latest_for("x86_64").await?.unwrap().id, again.id);
    let promoted = releases::publish_staged_modules(root.path(), "9.9.7", true).await?;
    assert_eq!(promoted[0].sha256, releases::hex_digest(b"\0asm one"));

    let disk = laravel::storage::disk(&again.disk)?;
    for release in [again, second] {
        disk.delete(&release.storage_path).await?;
    }
    for module in AgentModule::query().get().await? {
        disk.delete(&module.storage_path).await?;
    }
    Ok(())
}

#[laravel::test]
async fn a_release_is_verified_only_by_a_new_connection_running_its_build(_app: Application) -> laravel::Result<()> {
    let release = releases::publish_release("9.9.6", "x86_64", b"verified host".to_vec()).await?;
    let hash = &release.sha256[..12];
    assert!(releases::runs_release(Some(&release.version), &release));
    assert!(releases::runs_release(Some(&format!("0.0.1+{hash}")), &release));
    assert!(!releases::runs_release(Some("9.9.6+000000000000"), &release));
    assert!(!releases::runs_release(Some("9.9.6"), &release));
    assert!(!releases::runs_release(None, &release));

    let user = create!(User {
        name: "Release Owner",
        email: "release-owner@example.com",
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "release-node",
        host: "10.0.0.8",
    })
    .await?;
    update!(server {
        agent_status: AgentStatus::Connected,
        agent_version: Some(release.version.clone()),
        agent_connected_at: Some(laravel::now()),
    })
    .await?;
    let connected_at = Server::query().find_or_fail(server.id).await?.agent_connected_at;
    let now = std::time::Duration::ZERO;

    assert!(agent::wait_for_release(server.id, None, &release, now).await);
    assert!(
        !agent::wait_for_release(server.id, connected_at, &release, now).await,
        "the connection from before the restart proves nothing"
    );
    update!(server {
        agent_version: Some("9.9.5")
    })
    .await?;
    assert!(!agent::wait_for_release(server.id, None, &release, now).await);

    laravel::storage::disk(&release.disk)?
        .delete(&release.storage_path)
        .await?;
    Ok(())
}

#[laravel::test]
async fn retired_websocket_agent_releases_are_never_served_and_make_way_for_the_host(
    _app: Application,
) -> laravel::Result<()> {
    create!(AgentRelease {
        version: "9.9.8",
        arch: "x86_64",
        sha256: "legacy",
        size: 1,
        storage_path: "agent/x86_64/9.9.8/openoxide-agent",
        disk: "local",
        channel: "stable",
    })
    .await?;
    assert!(
        releases::latest_for("x86_64").await?.is_none(),
        "legacy builds cannot run on hosts"
    );

    let host = releases::publish_release("9.9.8", "x86_64", b"\x7fELF-host".to_vec()).await?;
    assert_eq!(releases::latest_for("x86_64").await?.unwrap().id, host.id);
    assert_eq!(AgentRelease::query().get().await?.len(), 1);
    laravel::storage::disk(&host.disk)?.delete(&host.storage_path).await?;
    Ok(())
}
