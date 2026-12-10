use super::*;
use crate::docker::DockerCli;

fn fake() -> DockerCli {
    DockerCli::new_local()
}

#[test]
fn network_create_builds_overlay_swarm_args() {
    let cli = fake();
    let args = NetworkCreate::new(&cli, "openoxide-network")
        .driver(crate::docker::NetworkDriver::Overlay)
        .attachable()
        .scope(crate::docker::NetworkScope::Swarm)
        .label("managed-by", "openoxide")
        .opt("encrypted", "")
        .build_args();

    assert!(args.iter().any(|i| i == "--driver"));
    assert!(args.iter().any(|i| i == "overlay"));
    assert!(args.iter().any(|i| i == "--attachable"));
    assert!(args.iter().any(|i| i == "--scope"));
    assert!(args.iter().any(|i| i == "swarm"));
    assert!(args.iter().any(|i| i == "managed-by=openoxide"));
    assert_eq!(args.last(), Some(&"openoxide-network".to_string()));
}
