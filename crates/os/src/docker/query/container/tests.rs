use super::create::ContainerCreate;
use super::types::RestartPolicy;
use crate::docker::DockerCli;

#[test]
fn restart_policy_display() {
    assert_eq!(RestartPolicy::No.to_string(), "no");
    assert_eq!(RestartPolicy::Always.to_string(), "always");
    assert_eq!(RestartPolicy::OnFailure(5).to_string(), "on-failure:5");
    assert_eq!(RestartPolicy::UnlessStopped.to_string(), "unless-stopped");
}

#[test]
fn create_builds_args_correctly() {
    let cli = DockerCli::new_local();
    let builder = ContainerCreate::new(&cli, "nginx:latest")
        .name("web")
        .env("PORT", "80")
        .label("app", "web")
        .network("bridge")
        .publish(8080, 80)
        .volume("web-data", "/data")
        .bind_ro("/etc/nginx/nginx.conf", "/etc/nginx/nginx.conf")
        .memory("256m")
        .restart(RestartPolicy::UnlessStopped)
        .tty(false)
        .interactive()
        .detach()
        .privileged()
        .cap_add("NET_ADMIN")
        .add_host("host.docker.internal:host-gateway")
        .dns("8.8.8.8")
        .init();

    let opts = builder.build_opts();
    assert!(opts.iter().any(|i| i == "--name"));
    assert!(opts.iter().any(|i| i == "web"));
    assert!(opts.iter().any(|i| i == "--env"));
    assert!(opts.iter().any(|i| i == "PORT=80"));
    assert!(opts.iter().any(|i| i == "8080:80/tcp"));
    assert!(opts.iter().any(|i| i == "--restart"));
    assert!(opts.iter().any(|i| i == "unless-stopped"));
    assert!(opts.iter().any(|i| i == "--privileged"));
    assert!(opts.iter().any(|i| i == "--cap-add"));
    assert!(opts.iter().any(|i| i == "NET_ADMIN"));
    assert!(opts.iter().any(|i| i == "--add-host"));
    assert!(opts.iter().any(|i| i == "host.docker.internal:host-gateway"));
    assert!(opts.iter().any(|i| i == "--dns"));
    assert!(opts.iter().any(|i| i == "8.8.8.8"));
    assert!(opts.iter().any(|i| i == "--init"));
    assert!(!opts.iter().any(|i| i == "--tty"));
    assert!(opts.iter().any(|i| i == "--interactive"));
    assert!(opts.iter().any(|i| i == "--detach"));
    assert_eq!(opts.last(), Some(&"nginx:latest".to_string()));
}

#[test]
fn tty_enabled_when_true() {
    let cli = DockerCli::new_local();
    let opts = ContainerCreate::new(&cli, "alpine").tty(true).build_opts();
    assert!(opts.iter().any(|i| i == "--tty"));
}
