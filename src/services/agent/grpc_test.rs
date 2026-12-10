use super::*;

#[test]
fn parses_docker_stats_lines() {
    let line = r#"{"Name":"openoxide-svc-4","CPUPerc":"1.50%","MemUsage":"10MiB / 1GiB"}"#;
    let s = parse_stats_line(line).unwrap();
    assert_eq!(
        (s.name.as_str(), s.cpu_percent, s.mem_used),
        ("openoxide-svc-4", 1.5, 10 << 20)
    );
    assert_eq!(s.compose_project, None);
    let compose = r#"{"Name":"9-web-1","CPUPerc":"0.00%","MemUsage":"5MiB / 2GiB"}"#;
    assert_eq!(parse_stats_line(compose).unwrap().compose_project.as_deref(), Some("9"));
    assert!(parse_stats_line("not json").is_none());
}

#[test]
fn joins_commands_so_the_host_recovers_the_exact_argv() {
    let joined = shell_join("docker", &["run".into(), "it's a name".into(), "$(id)".into()]);
    assert_eq!(joined, r"'docker' 'run' 'it'\''s a name' '$(id)'");
}
