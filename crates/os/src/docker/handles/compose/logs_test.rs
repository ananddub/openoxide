use crate::docker::DockerCli;

#[test]
fn builds_flags_before_service_from_typed_methods() {
    let docker = DockerCli::new_local();
    let compose = docker.compose();
    let args = compose
        .logs("api")
        .file("compose.prod.yml")
        .project_directory("/srv/app")
        .project("production")
        .follow()
        .timestamps()
        .tail(250)
        .since("1h")
        .until("10m")
        .build_command_args();

    assert_eq!(args.first().map(String::as_str), Some("compose"));
    assert_eq!(args.last().map(String::as_str), Some("api"));
    assert!(args.windows(2).any(|pair| pair == ["--tail", "250"]));
    assert!(args.windows(2).any(|pair| pair == ["--since", "1h"]));
    assert!(args.windows(2).any(|pair| pair == ["--until", "10m"]));
}

#[test]
fn builds_all_services_without_empty_service_argument() {
    let docker = DockerCli::new_local();
    let compose = docker.compose();
    let args = compose.logs_all().tail(100).build_command_args();
    assert_eq!(args, ["compose", "logs", "--tail", "100"]);
}
