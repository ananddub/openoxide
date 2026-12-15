use app::models::{Destination, Registry, Server, SshKey, User, VaultProvider};
use laravel::model::create;
use laravel::testing::prelude::*;
use testcontainers::{
    GenericImage, ImageExt,
    core::{IntoContainerPort, WaitFor},
    runners::AsyncRunner,
};

#[laravel::test]
async fn testcontainer_real_registry_probe_works(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Registry Container Tester",
        email: "reg-container@example.com",
        password: "password123",
    })
    .await?;

    let container = GenericImage::new("registry", "2")
        .with_exposed_port(5000.tcp())
        .with_wait_for(WaitFor::message_on_stderr("listening on"))
        .start()
        .await
        .expect("registry:2 container should start");

    let host_port = container.get_host_port_ipv4(5000).await.unwrap();
    let registry_url = format!("http://127.0.0.1:{host_port}");

    app.post("/registries/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "registry_url": registry_url,
            "username": "testuser",
            "password": "testpassword",
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    app.post("/registries")
        .acting_as(&user)
        .form([
            ("name", "real-docker-registry"),
            ("registry_url", &registry_url),
            ("username", "testuser"),
            ("password", "testpassword"),
        ])
        .await
        .assert_redirect_to("/registries");

    let reg = Registry::query()
        .filter(Registry::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    app.post(format!("/registries/{}/test", reg.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    let updated = Registry::find(reg.id).await?.unwrap();
    assert_eq!(updated.last_test_status.as_deref(), Some("succeeded"));

    Ok(())
}

#[laravel::test]
async fn testcontainer_real_vault_probe_works(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Vault Container Tester",
        email: "vault-container@example.com",
        password: "password123",
    })
    .await?;

    let container = GenericImage::new("quay.io/openbao/openbao", "latest")
        .with_exposed_port(8200.tcp())
        .with_wait_for(WaitFor::message_on_stdout("Development mode should NOT be used"))
        .with_cmd([
            "server",
            "-dev",
            "-dev-root-token-id=root-token",
            "-dev-listen-address=0.0.0.0:8200",
        ])
        .start()
        .await
        .expect("openbao container should start");

    let host_port = container.get_host_port_ipv4(8200).await.unwrap();
    let api_url = format!("http://127.0.0.1:{host_port}");

    app.post("/vault-providers/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "provider_type": "HASHICORP",
            "api_url": api_url,
            "auth_token": "root-token",
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    app.post("/vault-providers")
        .acting_as(&user)
        .form([
            ("name", "real-vault"),
            ("provider_type", "HASHICORP"),
            ("api_url", &api_url),
            ("auth_token", "root-token"),
        ])
        .await
        .assert_redirect_to("/vault-providers");

    let vp = VaultProvider::query()
        .filter(VaultProvider::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    app.post(format!("/vault-providers/{}/test", vp.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    let updated = VaultProvider::find(vp.id).await?.unwrap();
    assert_eq!(updated.last_test_status.as_deref(), Some("succeeded"));

    Ok(())
}

#[laravel::test]
async fn testcontainer_real_s3_probe_works(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "S3 Container Tester",
        email: "s3-container@example.com",
        password: "password123",
    })
    .await?;

    let container = GenericImage::new("cgr.dev/chainguard/minio", "latest")
        .with_exposed_port(9000.tcp())
        .with_wait_for(WaitFor::message_on_stderr("API:"))
        .with_env_var("MINIO_ROOT_USER", "minioadmin")
        .with_env_var("MINIO_ROOT_PASSWORD", "minioadmin")
        .with_copy_to("/data/openoxide-backups/.keep", Vec::<u8>::new())
        // The copied bucket directory belongs to root; the image's default user cannot write to it.
        .with_user("root")
        .with_cmd(["server", "/data"])
        .start()
        .await
        .expect("minio container should start");

    let host_port = container.get_host_port_ipv4(9000).await.unwrap();
    let endpoint = format!("http://127.0.0.1:{host_port}");

    app.post("/destinations/test")
        .acting_as(&user)
        .json(serde_json::json!({
            "provider": "minio",
            "bucket": "openoxide-backups",
            "region": "us-east-1",
            "endpoint": endpoint,
            "access_key": "minioadmin",
            "secret_access_key": "minioadmin",
        }))
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    app.post("/destinations")
        .acting_as(&user)
        .form([
            ("name", "real-s3-mock"),
            ("provider", "minio"),
            ("bucket", "openoxide-backups"),
            ("region", "us-east-1"),
            ("endpoint", &endpoint),
            ("access_key", "minioadmin"),
            ("secret_access_key", "minioadmin"),
        ])
        .await
        .assert_redirect_to("/destinations");

    let dest = Destination::query()
        .filter(Destination::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    app.post(format!("/destinations/{}/test", dest.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("ok", true);

    let updated = Destination::find(dest.id).await?.unwrap();
    assert_eq!(updated.last_test_status.as_deref(), Some("succeeded"));

    Ok(())
}

#[laravel::test]
async fn testcontainer_real_ssh_server_test_works(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "SSH Container Tester",
        email: "ssh-container@example.com",
        password: "password123",
    })
    .await?;

    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "real-ssh-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");

    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    let container = GenericImage::new("lscr.io/linuxserver/openssh-server", "latest")
        .with_exposed_port(2222.tcp())
        .with_wait_for(WaitFor::message_on_stdout("[ls.io-init] done."))
        .with_env_var("PUID", "1000")
        .with_env_var("PGID", "1000")
        .with_env_var("TZ", "UTC")
        .with_env_var("USER_NAME", "deploy")
        .with_env_var("PUBLIC_KEY", key.public_key.trim())
        .with_env_var("SUDO_ACCESS", "true")
        .start()
        .await
        .expect("openssh-server container should start");

    let host_port = container.get_host_port_ipv4(2222).await.unwrap();

    app.post("/servers")
        .acting_as(&user)
        .form([
            ("name", "real-ssh-container"),
            ("host", "127.0.0.1"),
            ("port", &host_port.to_string()),
            ("username", "deploy"),
            ("ssh_key_id", &key.id.to_string()),
        ])
        .await
        .assert_redirect_to("/servers");

    let server = Server::query()
        .filter(Server::user_id.eq(user.id))
        .first()
        .await?
        .unwrap();

    app.post(format!("/servers/{}/test", server.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/servers");

    let updated = Server::find(server.id).await?.unwrap();
    assert_eq!(format!("{:?}", updated.status), "Online");

    Ok(())
}
