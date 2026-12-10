use super::*;

#[test]
fn typed_commands_become_single_program_invocations() {
    let (program, args, stdin) = CommandKind::DockerRun {
        image: "nginx".into(),
        name: "web".into(),
        env: vec![("A".into(), "b".into())],
        ports: vec![(8080, 80)],
        args: vec![],
    }
    .invocation();
    assert_eq!(program, "docker");
    assert_eq!(
        args,
        [
            "container",
            "run",
            "--detach",
            "--name",
            "web",
            "--env",
            "A=b",
            "--publish",
            "8080:80/tcp",
            "nginx"
        ]
    );
    assert!(stdin.is_none());

    let (program, args, _) = CommandKind::DockerLogs {
        name: "web".into(),
        tail: Some(99_999),
    }
    .invocation();
    assert_eq!((program.as_str(), args[3].as_str()), ("docker", "5000"));
}

#[test]
fn payloads_round_trip() {
    let kind = CommandKind::Exec {
        program: "docker".into(),
        args: vec!["ps".into()],
        stdin: None,
    };
    let back: CommandKind = serde_json::from_str(&serde_json::to_string(&kind).unwrap()).unwrap();
    assert_eq!(back, kind);
}

#[test]
fn git_urls_are_never_read_as_options() {
    let (program, args, _) = CommandKind::GitClone {
        url: "--upload-pack=evil".into(),
        dest: "/tmp/app".into(),
        branch: Some("main".into()),
    }
    .invocation();
    assert_eq!(program, "git");
    assert_eq!(
        args,
        ["clone", "--branch", "main", "--", "--upload-pack=evil", "/tmp/app"]
    );
}
