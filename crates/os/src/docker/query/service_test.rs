use super::*;
use crate::docker::DockerCli;

fn fake() -> DockerCli {
    DockerCli::new_local()
}

#[test]
fn update_builds_correct_args() {
    let cli = fake();
    let args = ServiceUpdate::new(&cli, "myapp")
        .image("myapp:v2")
        .replicas(3)
        .label_add("version", "v2")
        .label_rm("old-label")
        .env_add("FEATURE", "on")
        .limit_memory("512m")
        .update_parallelism(1)
        .update_delay("10s")
        .force()
        .build_args();

    assert_eq!(&args[0..2], &["service", "update"]);
    assert!(args.iter().any(|i| i == "--image"));
    assert!(args.iter().any(|i| i == "myapp:v2"));
    assert!(args.iter().any(|i| i == "--replicas"));
    assert!(args.iter().any(|i| i == "3"));
    assert!(args.iter().any(|i| i == "version=v2"));
    assert!(args.iter().any(|i| i == "--label-rm"));
    assert!(args.iter().any(|i| i == "old-label"));
    assert!(args.iter().any(|i| i == "FEATURE=on"));
    assert!(args.iter().any(|i| i == "--limit-memory"));
    assert!(args.iter().any(|i| i == "--force"));
    assert_eq!(args.last(), Some(&"myapp".to_string()));
}
