use super::*;
use crate::docker::DockerCli;

fn fake() -> DockerCli {
    DockerCli::new_local()
}

#[test]
fn volume_create_nfs_args() {
    let cli = fake();
    let args = VolumeCreate::new(&cli, "nfs-data")
        .driver(crate::docker::VolumeDriver::Local)
        .opt("type", "nfs")
        .opt("o", "addr=10.0.0.1,rw")
        .opt("device", ":/exports/data")
        .label("managed-by", "openoxide")
        .build_args();

    assert!(args.iter().any(|i| i == "--driver"));
    assert!(args.iter().any(|i| i == "local"));
    assert!(args.iter().any(|i| i == "type=nfs"));
    assert!(args.iter().any(|i| i == "o=addr=10.0.0.1,rw"));
    assert!(args.iter().any(|i| i == "managed-by=openoxide"));
    assert_eq!(args.last(), Some(&"nfs-data".to_string()));
}
