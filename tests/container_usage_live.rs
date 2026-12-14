//! Container CPU and memory on an SSH-only server: the Engine stats API over a forwarded Docker
//! socket. The "server" is an sshd container sharing this machine's Docker daemon.

use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app::models::{Server, ServerTransport, SshKey, User};
use app::services::container_usage;
use app::services::server_executor::ServerExecutor;
use laravel::model::create;
use laravel::testing::prelude::*;
use testcontainers::core::{CgroupnsMode, IntoContainerPort, Mount, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{GenericImage, ImageExt};

const SSHD: &str = "apk add --no-cache docker-cli >/dev/null \
    && ssh-keygen -A >/dev/null \
    && mkdir -p /root/.ssh && echo \"$PUBLIC_KEY\" > /root/.ssh/authorized_keys \
    && sed -i 's/^root:!/root:*/' /etc/shadow \
    && echo ready \
    && exec /usr/sbin/sshd.pam -D -e -f /dev/null -p 2222 -o PermitRootLogin=yes -o UsePAM=yes";
const BUSY: &str = "openoxide-svc-990002";

fn docker(args: &[&str]) -> String {
    let output = Command::new("docker").args(args).output().unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// Sockets held by the sshd processes of one container: each forwarded channel is one.
fn forwarded_sockets(sshd: &str) -> usize {
    let script = format!(
        "for p in /proc/[0-9]*; do grep -q {sshd} $p/cgroup 2>/dev/null \
         && grep -q sshd-session $p/cmdline && ls -l $p/fd; done 2>/dev/null | grep -c socket:"
    );
    docker(&["exec", sshd, "sh", "-c", &script]).parse().unwrap_or(0)
}

async fn eventually(what: &str, check: impl Fn() -> bool) -> Duration {
    let began = Instant::now();
    while !check() {
        assert!(began.elapsed() < Duration::from_secs(15), "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    began.elapsed()
}

#[laravel::test]
#[ignore = "needs Docker and lets a throwaway container drive it"]
async fn an_ssh_only_server_reports_usage_from_the_engine_api(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Usage Owner",
        email: "usage@example.com",
        password: "password123",
    })
    .await?;
    app.post("/ssh-keys")
        .acting_as(&user)
        .form([("name", "usage-key"), ("generate", "true")])
        .await
        .assert_redirect_to("/ssh-keys");
    let key = SshKey::query()
        .filter(SshKey::user_id.eq(user.id))
        .first_or_fail()
        .await?;

    let sshd = GenericImage::new("lscr.io/linuxserver/openssh-server", "latest")
        .with_entrypoint("/bin/sh")
        .with_exposed_port(2222.tcp())
        .with_wait_for(WaitFor::message_on_stdout("ready"))
        .with_cmd(["-c", SSHD])
        .with_env_var("PUBLIC_KEY", key.public_key.trim())
        .with_mount(Mount::bind_mount("/var/run/docker.sock", "/var/run/docker.sock"))
        .with_security_opt("label=disable")
        .with_cgroupns_mode(CgroupnsMode::Host)
        .with_host_config_modifier(|host| host.pid_mode = Some("host".into()))
        .start()
        .await
        .expect("sshd container should start");
    let busy = GenericImage::new("alpine", "latest")
        .with_container_name(BUSY)
        .with_cmd(["sh", "-c", "while :; do :; done"])
        .with_host_config_modifier(|host| {
            host.nano_cpus = Some(500_000_000);
            host.memory = Some(128 << 20);
        })
        .start()
        .await
        .expect("busy container should start");
    let server = create!(Server {
        user_id: user.id,
        name: "ssh-only",
        host: "127.0.0.1",
        port: i32::from(sshd.get_host_port_ipv4(2222).await.unwrap()),
        username: "root",
        ssh_key_id: Some(key.id),
        transport: ServerTransport::Ssh,
    })
    .await?;

    // The polling page.
    let began = Instant::now();
    let response = app
        .get(format!("/servers/{}/containers", server.id))
        .acting_as(&user)
        .await;
    response.assert_ok();
    let polled = response.json();
    let row = polled["containers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == BUSY)
        .unwrap_or_else(|| panic!("no busy container in {polled}"));
    let cpu = row["cpu_percent"].as_f64().expect("cpu");
    assert!((35.0..65.0).contains(&cpu), "{cpu}");
    assert!(row["mem_used"].as_u64().is_some_and(|used| used > 0));
    println!("poll answered in {:?} with {cpu}% CPU", began.elapsed());

    // The stream.
    let samples = Arc::new(Mutex::new(Vec::new()));
    let recorded = samples.clone();
    let api = ServerExecutor::new(&server)
        .unwrap()
        .docker_api_over_ssh()
        .await
        .unwrap();
    let following = tokio::spawn(container_usage::follow(api, move |stat| {
        if stat.name == BUSY {
            recorded.lock().unwrap().push((Instant::now(), stat.cpu_percent));
        }
    }));
    let first = eventually("first sample", || !samples.lock().unwrap().is_empty()).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    let mut gaps: Vec<Duration> = samples
        .lock()
        .unwrap()
        .windows(2)
        .map(|pair| pair[1].0 - pair[0].0)
        .collect();
    gaps.sort();
    println!(
        "first sample {first:?}; median gap {:?}, max {:?}",
        gaps[gaps.len() / 2],
        gaps[gaps.len() - 1]
    );
    assert!(gaps[gaps.len() / 2] < Duration::from_millis(1_500));

    for (cpus, low) in [("0.1", true), ("0.5", false), ("0.1", true), ("0.5", false)] {
        tokio::time::sleep(Duration::from_secs(3)).await;
        docker(&["update", "--cpus", cpus, BUSY]);
        let changed = Instant::now();
        let seen = eventually("the CPU change is sampled", || {
            samples
                .lock()
                .unwrap()
                .iter()
                .any(|&(at, cpu)| at > changed && (cpu < 30.0) == low)
        })
        .await;
        println!("{cpus} CPUs seen after {seen:?}");
    }

    let streaming = forwarded_sockets(sshd.id());
    docker(&["stop", "-t", "0", busy.id()]);
    eventually("a stopped container's channel closes", || {
        forwarded_sockets(sshd.id()) < streaming
    })
    .await;
    following.abort();
    let closed = eventually("the SSH connection closes", || forwarded_sockets(sshd.id()) == 0).await;
    println!("{streaming} sshd sockets while streaming, none {closed:?} after the viewer left");
    Ok(())
}
