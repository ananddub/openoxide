use super::*;

fn build(strategy: BuildStrategy) -> Build {
    Build {
        source_dir: "/opt/app".into(),
        image: "app:1".into(),
        strategy,
        variables: vec![("GREETING".into(), "hello; rm -rf /".into())],
        install_command: None,
        build_command: None,
        start_command: None,
    }
}

fn lines(plan: &Plan) -> Vec<String> {
    plan.commands
        .iter()
        .map(|command| format!("{} {}", command.program, command.args.join(" ")))
        .collect()
}

fn dockerfile(dockerfile: &str, context: &str) -> BuildStrategy {
    BuildStrategy::Dockerfile {
        dockerfile: dockerfile.into(),
        context: context.into(),
        target: None,
    }
}

#[test]
fn dockerfile_defaults_and_keeps_each_variable_as_one_argument() {
    let plan = build(dockerfile("", "")).plan().unwrap();

    assert_eq!(
        plan.commands[0].args,
        [
            "image",
            "build",
            "--file",
            "/opt/app/Dockerfile",
            "--tag",
            "app:1",
            "--progress",
            "plain",
            "--build-arg",
            "GREETING=hello; rm -rf /",
            "/opt/app",
        ]
    );
    assert_eq!(plan.tool, None);
}

#[test]
fn paths_cannot_leave_the_repository() {
    assert!(build(dockerfile("../Dockerfile", "")).plan().is_err());
    assert!(build(dockerfile("", "a/../..")).plan().is_err());
}

#[test]
fn nixpacks_and_buildpacks_name_the_image() {
    let nixpacks = build(BuildStrategy::Nixpacks).plan().unwrap();
    let heroku = build(BuildStrategy::Heroku {
        version: Some("24".into()),
    })
    .plan()
    .unwrap();
    let paketo = build(BuildStrategy::Paketo).plan().unwrap();

    assert_eq!(nixpacks.tool, Some(Tool::Nixpacks));
    assert!(lines(&nixpacks)[0].starts_with("nixpacks build /opt/app --name app:1 --env GREETING="));
    assert!(lines(&heroku)[0].starts_with("pack build app:1 --path /opt/app --builder heroku/builder:24"));
    assert!(lines(&paketo)[0].contains(PAKETO_BUILDER));
}

#[test]
fn railpack_prepares_a_plan_then_builds_it_with_the_matching_frontend() {
    let plan = build(BuildStrategy::Railpack { version: None }).plan().unwrap();
    let lines = lines(&plan);

    assert!(lines[0].starts_with("railpack prepare /opt/app --plan-out /opt/app/railpack-plan.json"));
    assert!(lines[1].contains("--file /opt/app/railpack-plan.json"));
    assert!(lines[1].contains("railpack-frontend:v0.15.4"));
    for (key, value) in &plan.commands[1].env {
        assert!(lines[1].contains(&format!("--secret id={key},env={key}")));
        assert!(!lines[1].contains(value.as_str()));
    }
}

#[test]
fn static_spa_writes_nginx_files() {
    let strategy = |directory: &str| BuildStrategy::Static {
        publish_directory: directory.into(),
        spa: true,
    };
    let plan = build(strategy("dist")).plan().unwrap();

    assert_eq!(plan.files[0].0, "/opt/app/nginx.conf");
    assert!(plan.files[2].1.contains("COPY dist ."));
    assert!(build(strategy("dist\nRUN id")).plan().is_err());
}
