//! End-to-end and chaos tests against a throwaway Linux machine: a privileged `docker:dind` container
//! with its own Docker daemon, running the real static `openoxide-host` agent that dials the in-process
//! panel's tunnel listener over mTLS.
//!
//! Everything here is `#[ignore]`d; run it with
//! `cargo test --test e2e_chaos -- --ignored --nocapture --test-threads=1` or `scripts/e2e-chaos.sh`.
//! Nothing touches the host's own containers: each test starts one labelled sandbox and removes it
//! (with its volumes) when it ends, and the sandbox's published port is chosen by Docker.
//!
//! Needs Docker, the local images `docker:dind`, `traefik:v3` and `traefik/whoami` (pulled when missing),
//! and a musl `openoxide-host` (`OPENOXIDE_HOST_BIN`, otherwise built with clang as `scripts/build-host.sh` does).

use app::models::CertificateType;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use agent_grpc::tls::TunnelAcceptor;
use app::jobs::DeployService;
use app::models::{
    AgentStatus, Deployment, DeploymentStatus, Project, Server, ServerTransport, Service, ServiceDomain, ServiceKind,
    ServiceStatus, User,
};
use app::services::agent::grpc;
use app::services::{proxy, routing};
use laravel::context::Context;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use platform::utils::mtls::{generate_ca, sign_agent_leaf, sign_panel_identity};
use testcontainers::core::{ExecCommand, Host, IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const TOKEN_SECRET: &str = "e2e-secret";
const SERVER_NAME: &str = "host.docker.internal";
const SANDBOX_LABEL: &str = "openoxide-e2e-chaos";

fn say(message: impl std::fmt::Display) {
    println!("[e2e] {message}");
}

fn host_cli(args: &[&str]) -> (bool, String) {
    let output = Command::new("docker").args(args).output().expect("docker CLI");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    (output.status.success(), text.trim().to_string())
}

/// The static agent: `OPENOXIDE_HOST_BIN`, or a musl build of `host_runner`.
fn agent_binary() -> PathBuf {
    if let Ok(path) = std::env::var("OPENOXIDE_HOST_BIN") {
        return path.into();
    }
    let output = Command::new(env!("CARGO"))
        .args([
            "build",
            "-p",
            "host_runner",
            "--features",
            "tls",
            "--target",
            "x86_64-unknown-linux-musl",
            "--message-format=json",
        ])
        .env("CC_x86_64_unknown_linux_musl", "clang")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .stderr(Stdio::inherit())
        .output()
        .expect("cargo build of the musl agent");
    assert!(output.status.success(), "building the musl agent failed");
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|message| message["executable"].as_str().map(PathBuf::from))
        .next_back()
        .expect("cargo reports the agent executable")
}

/// A throwaway Linux machine with its own Docker daemon and the agent dialling the panel.
struct Machine {
    container: ContainerAsync<GenericImage>,
    id: String,
}

impl Machine {
    async fn sh(&self, script: &str) -> (i64, String) {
        let mut result = self
            .container
            .exec(ExecCommand::new(["sh", "-c", script]))
            .await
            .expect("exec in sandbox");
        let mut out = String::from_utf8_lossy(&result.stdout_to_vec().await.unwrap_or_default()).to_string();
        out.push_str(&String::from_utf8_lossy(
            &result.stderr_to_vec().await.unwrap_or_default(),
        ));
        let code = result.exit_code().await.ok().flatten().unwrap_or(-1);
        (code, out.trim().to_string())
    }

    async fn docker(&self, args: &str) -> (i64, String) {
        self.sh(&format!("docker {args}")).await
    }

    /// Starts the agent under a restart loop, as systemd's `Restart=always` runs it on a real host.
    async fn start_agent(&self) {
        let (code, out) = self
            .sh("nohup sh /usr/local/bin/run-agent.sh >/tmp/agent.log 2>&1 &")
            .await;
        assert_eq!(code, 0, "{out}");
    }

    /// SIGKILLs the agent process; the restart loop brings it back unless that loop is stopped too.
    async fn kill_agent(&self, stop_supervisor: bool) {
        if stop_supervisor {
            self.sh("pkill -f run-agent.sh || true").await;
        }
        self.sh("kill -9 $(pidof openoxide-host) 2>/dev/null || true").await;
    }

    /// A raw HTTP/1.1 request to the sandbox's port 80 with the given `Host`, like `curl -H Host:`.
    async fn curl(&self, host: &str, path: &str) -> Option<(u16, String)> {
        let attempt = async {
            // Docker hands out a new host port when the sandbox is restarted.
            let port = self.container.get_host_port_ipv4(80).await.ok()?;
            let mut stream = TcpStream::connect(("127.0.0.1", port)).await.ok()?;
            let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
            stream.write_all(request.as_bytes()).await.ok()?;
            let mut response = Vec::new();
            stream.read_to_end(&mut response).await.ok()?;
            let text = String::from_utf8_lossy(&response).to_string();
            let status = text.split_whitespace().nth(1)?.parse().ok()?;
            Some((status, text))
        };
        tokio::time::timeout(Duration::from_secs(5), attempt)
            .await
            .ok()
            .flatten()
    }

    async fn routes(&self, host: &str) -> String {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let seen = self.curl(host, "/").await;
            if let Some((200, body)) = seen {
                return body;
            }
            if Instant::now() > deadline {
                let (_, diagnostics) = self
                    .sh("docker ps -a; echo ---; ls -la /var/lib/openoxide/traefik/dynamic; cat /var/lib/openoxide/traefik/dynamic/*.yml; echo ---; docker logs --tail 30 openoxide-traefik 2>&1")
                    .await;
                panic!("{host} was not routed within 60s (last response: {seen:?})\n{diagnostics}");
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }

    async fn remove(self) {
        let id = self.id.clone();
        drop(self.container);
        // The dind data volume is anonymous; `rm -v` drops it with the container.
        host_cli(&["rm", "-f", "-v", &id]);
    }
}

async fn eventually_some<T, F, Fut>(what: &str, seconds: u64, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Option<T>>,
{
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        if let Some(value) = check().await {
            return value;
        }
        assert!(
            Instant::now() < deadline,
            "timed out after {seconds}s waiting for: {what}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn load_images(machine_id: &str, images: &[&str]) {
    for image in images {
        if !host_cli(&["image", "inspect", image]).0 {
            let (ok, out) = host_cli(&["pull", image]);
            assert!(ok, "could not pull {image}: {out}");
        }
    }
    let mut save = Command::new("docker")
        .arg("save")
        .args(images)
        .stdout(Stdio::piped())
        .spawn()
        .expect("docker save");
    let load = Command::new("docker")
        .args(["exec", "-i", machine_id, "docker", "load"])
        .stdin(save.stdout.take().unwrap())
        .output()
        .expect("docker load in sandbox");
    assert!(
        save.wait().unwrap().success() && load.status.success(),
        "loading images into the sandbox failed"
    );
}

struct Panel {
    server: Server,
    machine: Machine,
    service: Service,
}

/// Opens the panel's mTLS tunnel listener on every interface, which the sandbox reaches through the
/// host gateway.
async fn serve_tunnels(acceptor: TunnelAcceptor) -> u16 {
    let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let context = Context::current().expect("tests run inside the application");
    tokio::spawn(context.scope(grpc::serve_tunnels_with(listener, Some(acceptor))));
    port
}

/// A fresh sandbox whose agent is connected, with Traefik running and one `whoami` service ready to deploy.
async fn boot(tag: &str) -> laravel::Result<Panel> {
    let user = create!(User {
        name: "E2E",
        email: format!("{tag}@example.com").as_str(),
        password: "password123",
    })
    .await?;
    let mut server = create!(Server {
        user_id: user.id,
        name: "sandbox",
        host: "127.0.0.1",
        agent_token: Some(TOKEN_SECRET),
    })
    .await?;
    update!(server {
        transport: ServerTransport::Agent,
        // The sandbox has no certificates, so plain HTTP must not bounce to HTTPS.
        proxy_http_redirect: false,
    })
    .await?;

    let ca = generate_ca().unwrap();
    let panel_identity = sign_panel_identity(&ca.cert_pem, &ca.key_pem, &[SERVER_NAME.to_string()]).unwrap();
    let leaf = sign_agent_leaf(&ca.cert_pem, &ca.key_pem, server.id as i64, &[]).unwrap();
    let acceptor = TunnelAcceptor::new(&ca.cert_pem, &panel_identity.cert, &panel_identity.key).unwrap();
    let port = serve_tunnels(acceptor).await;

    let script = format!(
        "#!/bin/sh\nwhile true; do\n  env OPENOXIDE_TOKEN={id}.{TOKEN_SECRET} OPENOXIDE_INSTANCE_ID=e2e-{tag} \\\n    OPENOXIDE_TUNNEL_URL={SERVER_NAME}:{port} OPENOXIDE_TUNNEL_TLS=1 OPENOXIDE_GRPC_LISTEN=off \\\n    OPENOXIDE_TUNNEL_CA=/certs/ca.crt OPENOXIDE_TUNNEL_CLIENT_CERT=/certs/agent.crt \\\n    OPENOXIDE_TUNNEL_CLIENT_KEY=/certs/agent.key OPENOXIDE_TUNNEL_SERVER_NAME={SERVER_NAME} \\\n    /usr/local/bin/openoxide-host\n  sleep 1\ndone\n",
        id = server.id,
    );
    let run_id = format!("{tag}-{}", uuid::Uuid::new_v4().simple());
    let image = GenericImage::new("docker", "dind")
        .with_exposed_port(80.tcp())
        .with_wait_for(WaitFor::message_on_stderr("API listen on"))
        .with_privileged(true)
        .with_env_var("DOCKER_TLS_CERTDIR", "")
        .with_label(SANDBOX_LABEL, run_id.as_str())
        .with_container_name(format!("e2e-chaos-{run_id}"))
        .with_host(SERVER_NAME, Host::HostGateway)
        .with_startup_timeout(Duration::from_secs(120))
        .with_copy_to("/usr/local/bin/openoxide-host", agent_binary())
        .with_copy_to("/usr/local/bin/run-agent.sh", script.into_bytes())
        .with_copy_to("/certs/ca.crt", ca.cert_pem.into_bytes())
        .with_copy_to("/certs/agent.crt", leaf.cert.into_bytes())
        .with_copy_to("/certs/agent.key", leaf.key.into_bytes());
    let container = image.start().await.expect("dind sandbox starts");
    let id = container.id().to_string();
    let machine = Machine {
        container,
        id: id.clone(),
    };
    say(format!("sandbox {} up, tunnel listener on :{port}", &id[..12]));

    machine.sh("chmod +x /usr/local/bin/openoxide-host").await;
    eventually_some("the sandbox Docker daemon", 60, || async {
        (machine.docker("info >/dev/null 2>&1").await.0 == 0).then_some(())
    })
    .await;
    load_images(&id, &["traefik:v3", "traefik/whoami:latest"]);
    for version in ["v1", "v2"] {
        // Distinct image ids, so a rollback is distinguishable from a redeploy: each answers with its own name.
        let (code, out) = machine
            .sh(&format!(
                "docker create --name seed-{version} traefik/whoami:latest >/dev/null && \
                 docker commit -c 'ENV WHOAMI_NAME={version}' seed-{version} e2e/whoami:{version} >/dev/null && \
                 docker rm seed-{version} >/dev/null"
            ))
            .await;
        assert_eq!(code, 0, "{out}");
    }

    machine.start_agent().await;
    let server = wait_live(server.id).await;
    say("agent connected over mTLS");

    proxy::ensure(&server).await.expect("traefik starts in the sandbox");
    say("traefik running in the sandbox");

    let project = create!(Project {
        user_id: user.id,
        name: "e2e",
        slug: format!("e2e-{tag}").as_str(),
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "whoami",
        kind: ServiceKind::App,
        image: Some("e2e/whoami:v1"),
        // Published on the sandbox too, so it must not collide with Traefik on 80.
        port: 8081,
        start_command: Some("--port 8081"),
    })
    .await?;
    create!(ServiceDomain {
        service_id: service.id,
        host: "whoami.e2e.test",
        path: "/",
        port: 8081,
        https: false,
        certificate_type: CertificateType::None,
    })
    .await?;

    Ok(Panel {
        server: Server::query().find_or_fail(server.id).await?,
        machine,
        service: Service::query().find_or_fail(service.id).await?,
    })
}

async fn wait_live(server_id: u64) -> Server {
    eventually_some("the agent to be live", 60, || async {
        Server::find(server_id).await.unwrap().filter(grpc::is_grpc_live)
    })
    .await
}

async fn deploy(service: &Service, rollback_of: Option<u64>, image: Option<&str>) -> laravel::Result<Deployment> {
    if let Some(image) = image {
        let mut service = Service::query().find_or_fail(service.id).await?;
        update!(service { image: Some(image) }).await?;
    }
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Queued,
        rollback_of_id: rollback_of,
    })
    .await?;
    DeployService {
        deployment_id: deployment.id,
    }
    .handle()
    .await?;
    Deployment::query().find_or_fail(deployment.id).await
}

/// Starts a deployment in the background and waits until it is running.
async fn deploy_in_background(
    service: &Service,
) -> laravel::Result<(u64, tokio::task::JoinHandle<laravel::Result<()>>)> {
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Queued,
    })
    .await?;
    let id = deployment.id;
    let context = Context::current().expect("tests run inside the application");
    let job = tokio::spawn(context.scope(async move { DeployService { deployment_id: id }.handle().await }));
    eventually_some("the deployment to start", 30, || async {
        Deployment::find(id)
            .await
            .unwrap()
            .filter(|d| d.status != DeploymentStatus::Queued)
    })
    .await;
    Ok((id, job))
}

async fn settled(id: u64, seconds: u64) -> Deployment {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        let deployment = Deployment::find(id).await.unwrap().expect("deployment exists");
        if deployment.status.is_finished() {
            return deployment;
        }
        if Instant::now() > deadline {
            let commands = app::models::AgentCommand::query().get().await.unwrap_or_default();
            let rows: Vec<String> = commands
                .iter()
                .map(|c| format!("#{} {:?} {}", c.id, c.status, c.payload))
                .collect();
            panic!(
                "deployment {id} still {:?} after {seconds}s\nlogs: {:?}\nagent commands: {rows:#?}",
                deployment.status,
                deployment.logs().await
            );
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

async fn running_image(panel: &Panel) -> String {
    panel
        .machine
        .docker(&format!(
            "inspect -f '{{{{.Config.Image}}}}' {}",
            app::services::deploy::container_name(panel.service.id)
        ))
        .await
        .1
}

#[ignore = "needs Docker; run with --ignored"]
#[laravel::test]
async fn e2e_agent_connects_deploys_routes_and_rolls_back(_app: Application) -> laravel::Result<()> {
    let panel = boot("flow").await?;

    let first = deploy(&panel.service, None, None).await?;
    assert_eq!(first.status, DeploymentStatus::Succeeded, "{:?}", first.logs().await);
    assert!(first.image_ref.is_some());
    say("deployment 1 (whoami v1) succeeded");

    let body = panel.machine.routes("whoami.e2e.test").await;
    assert!(body.contains("Hostname:") && body.contains("Name: v1"), "{body}");
    let (status, _) = panel
        .machine
        .curl("unrouted.e2e.test", "/")
        .await
        .expect("traefik answers");
    assert_eq!(status, 404, "a Host with no router gets Traefik's 404");
    say("Traefik routes whoami.e2e.test to the container (curl -H Host:), others 404");

    let second = deploy(&panel.service, None, Some("e2e/whoami:v2")).await?;
    assert_eq!(second.status, DeploymentStatus::Succeeded, "{:?}", second.logs().await);
    assert_eq!(running_image(&panel).await, "e2e/whoami:v2");
    assert!(panel.machine.routes("whoami.e2e.test").await.contains("Name: v2"));

    let rollback = deploy(&panel.service, Some(first.id), None).await?;
    assert_eq!(
        rollback.status,
        DeploymentStatus::Succeeded,
        "{:?}",
        rollback.logs().await
    );
    assert_eq!(
        rollback.image_ref, first.image_ref,
        "rollback reuses the first release's image"
    );
    assert!(
        panel.machine.routes("whoami.e2e.test").await.contains("Name: v1"),
        "rollback restarts the first release"
    );
    let service = Service::query().find_or_fail(panel.service.id).await?;
    assert_eq!(service.status, ServiceStatus::Running);
    say("rolled back to whoami v1 and still routed");

    panel.machine.remove().await;
    Ok(())
}

#[ignore = "needs Docker; run with --ignored"]
#[laravel::test]
async fn chaos_agent_disconnect_mid_deploy_never_sticks_in_running(_app: Application) -> laravel::Result<()> {
    let panel = boot("midkill").await?;

    // The kill lands at a different point of the deployment's command sequence each round.
    for (round, delay_ms) in [0u64, 150, 400, 900].into_iter().enumerate() {
        let (id, job) = deploy_in_background(&panel.service).await?;
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        panel.machine.kill_agent(true).await;
        say(format!(
            "round {round}: agent killed {delay_ms}ms into the deploy, supervisor stopped"
        ));

        let finished = settled(id, 90).await;
        let _ = job.await;
        say(format!("round {round}: deployment ended as {:?}", finished.status));
        // Either the deploy beat the kill, or it failed with a recorded reason; never active forever.
        assert!(finished.is_finished_cleanly(), "{finished:?}");
        if finished.status == DeploymentStatus::Failed {
            assert!(!finished.logs().await.is_empty(), "failure has a reason");
            let service = Service::query().find_or_fail(panel.service.id).await?;
            assert_eq!(service.status, ServiceStatus::Failed);
        }

        panel.machine.start_agent().await;
        wait_live(panel.server.id).await;
        let retry = deploy(&panel.service, None, None).await?;
        assert_eq!(retry.status, DeploymentStatus::Succeeded, "{:?}", retry.logs().await);
        panel.machine.routes("whoami.e2e.test").await;
        say(format!(
            "round {round}: agent restarted; the retried deployment succeeded and routes"
        ));
    }

    panel.machine.remove().await;
    Ok(())
}

#[ignore = "needs Docker; run with --ignored"]
#[laravel::test]
async fn chaos_killed_agent_and_killed_machine_recover(_app: Application) -> laravel::Result<()> {
    let panel = boot("kill").await?;
    let first = deploy(&panel.service, None, None).await?;
    assert_eq!(first.status, DeploymentStatus::Succeeded, "{:?}", first.logs().await);
    panel.machine.routes("whoami.e2e.test").await;

    // 1. The agent dies (the supervisor restarts it): the panel must see it go and come back.
    panel.machine.kill_agent(false).await;
    let live_again = wait_live(panel.server.id).await;
    say(format!(
        "agent restarted by its supervisor, instance {:?}",
        live_again.agent_instance_id
    ));
    let redeploy = deploy(&panel.service, None, None).await?;
    assert_eq!(
        redeploy.status,
        DeploymentStatus::Succeeded,
        "{:?}",
        redeploy.logs().await
    );

    // 2. The whole machine is SIGKILLed and started again: Docker restarts Traefik (unless-stopped) and
    // the panel reconnects the agent once it is relaunched; the service container comes back with the
    // daemon only if it has a restart policy, so a redeploy reconciles it either way.
    let (ok, out) = host_cli(&["kill", &panel.machine.id]);
    assert!(ok, "{out}");
    let (ok, out) = host_cli(&["start", &panel.machine.id]);
    assert!(ok, "{out}");
    say("sandbox container SIGKILLed and started again");
    eventually_some("the sandbox daemon", 60, || async {
        (panel.machine.docker("info >/dev/null 2>&1").await.0 == 0).then_some(())
    })
    .await;
    panel.machine.start_agent().await;
    wait_live(panel.server.id).await;

    let ensured = proxy::ensure(&Server::query().find_or_fail(panel.server.id).await?)
        .await
        .expect("proxy reconciles");
    say(format!("proxy reconcile started something: {ensured}"));
    let after = deploy(&panel.service, None, None).await?;
    assert_eq!(after.status, DeploymentStatus::Succeeded, "{:?}", after.logs().await);
    panel.machine.routes("whoami.e2e.test").await;
    say("after the machine kill the panel reconciled traefik and the service");

    panel.machine.remove().await;
    Ok(())
}

#[ignore = "needs Docker; run with --ignored"]
#[laravel::test]
async fn chaos_command_failure_disk_full_and_stalls_leave_a_retryable_error(_app: Application) -> laravel::Result<()> {
    let panel = boot("faults").await?;

    // A command that fails (the image does not exist anywhere): a clean `failed` with the reason.
    let broken = deploy(&panel.service, None, Some("e2e/does-not-exist:nope")).await?;
    assert_eq!(broken.status, DeploymentStatus::Failed);
    assert!(!broken.logs().await.trim().is_empty());
    assert_eq!(
        Service::query().find_or_fail(panel.service.id).await?.status,
        ServiceStatus::Failed
    );
    say("missing image: deployment failed cleanly with logs");
    let fixed = deploy(&panel.service, None, Some("e2e/whoami:v1")).await?;
    assert_eq!(fixed.status, DeploymentStatus::Succeeded, "{:?}", fixed.logs().await);
    say("retry with a valid image succeeded");

    // Disk full: a 4 KiB tmpfs over the Traefik dynamic directory makes the route file unwritable.
    let dynamic = "/var/lib/openoxide/traefik/dynamic";
    let (code, out) = panel
        .machine
        .sh(&format!("mkdir -p {dynamic} && mount -t tmpfs -o size=4k tmpfs {dynamic} && dd if=/dev/zero of={dynamic}/fill bs=1k count=4 2>/dev/null; true"))
        .await;
    assert_eq!(code, 0, "{out}");
    let executor =
        app::services::server_executor::ServerExecutor::new(&Server::query().find_or_fail(panel.server.id).await?)
            .unwrap();
    let service = Service::query().find_or_fail(panel.service.id).await?;
    let synced = routing::sync(&service, &executor).await;
    say(format!("route sync on a full disk: {synced:?}"));
    assert!(synced.is_err(), "a full disk must be reported, not swallowed");
    panel.machine.sh(&format!("umount {dynamic}")).await;
    routing::sync(&service, &executor)
        .await
        .expect("sync succeeds once there is space");
    panel.machine.routes("whoami.e2e.test").await;
    say("disk full: sync errored cleanly and succeeded after space returned");

    // A stalled machine (frozen like a saturated link): the deploy waits and then finishes.
    let (id, job) = deploy_in_background(&panel.service).await?;
    host_cli(&["pause", &panel.machine.id]);
    say("sandbox frozen for 8s mid-deploy");
    tokio::time::sleep(Duration::from_secs(8)).await;
    host_cli(&["unpause", &panel.machine.id]);
    let stalled = settled(id, 180).await;
    let _ = job.await;
    say(format!("stalled deployment ended as {:?}", stalled.status));
    assert!(stalled.is_finished_cleanly(), "{stalled:?}");
    wait_live(panel.server.id).await;
    let retry = deploy(&panel.service, None, None).await?;
    assert_eq!(retry.status, DeploymentStatus::Succeeded, "{:?}", retry.logs().await);
    let server = Server::query().find_or_fail(panel.server.id).await?;
    assert_ne!(server.agent_status, AgentStatus::Updating);

    panel.machine.remove().await;
    Ok(())
}

trait Settled {
    fn is_finished_cleanly(&self) -> bool;
}

impl Settled for Deployment {
    /// Finished with a status and a finish time, never left active.
    fn is_finished_cleanly(&self) -> bool {
        self.status.is_finished() && self.finished_at.is_some()
    }
}
