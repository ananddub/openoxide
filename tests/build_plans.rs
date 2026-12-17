use app::jobs::deploy_service::{DeployPlan, plan_deploy};
use app::models::{Project, Service, ServiceKind, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

async fn app_service() -> laravel::Result<Service> {
    let user = create!(User {
        name: "Builder",
        email: "builder@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "build-project",
        slug: "build-project",
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
        kind: ServiceKind::App,
        repo_url: Some("https://example.com/web.git"),
        branch: "main",
        port: 3000,
    })
    .await?;

    Service::find_or_fail(service.id).await
}

/// The build commands, tool flag and published container port for a service.
fn planned(service: &Service) -> (Vec<String>, bool, u16) {
    let Ok(DeployPlan::App { build, container, .. }) = plan_deploy(service, "API_TOKEN=abc123", 7) else {
        panic!("expected an app plan");
    };
    let commands = build
        .commands
        .iter()
        .map(|command| format!("{} {}", command.program, command.args.join(" ")))
        .collect();

    (commands, build.tool.is_some(), container.publish.container)
}

#[laravel::test]
async fn services_without_a_build_type_build_their_dockerfile_without_runtime_secrets(
    _app: Application,
) -> laravel::Result<()> {
    let (commands, needs_tool, port) = planned(&app_service().await?);

    assert_eq!(
        commands,
        [format!(
            "docker image build --file /opt/openoxide/apps/{id}/Dockerfile --tag openoxide-svc-{id}:7 --progress plain /opt/openoxide/apps/{id}",
            id = 1
        )]
    );
    assert!(!needs_tool);
    assert_eq!(port, 3000);

    Ok(())
}

#[laravel::test]
async fn each_build_type_selects_its_builder(_app: Application) -> laravel::Result<()> {
    let mut service = app_service().await?;

    for (kind, command) in [
        ("NIXPACKS", "nixpacks build"),
        ("RAILPACK", "railpack prepare"),
        ("HEROKU", "--builder heroku/builder:"),
        ("PAKETO", "--builder paketobuildpacks/"),
    ] {
        update!(service { build_type: Some(kind) }).await?;
        let (commands, needs_tool, _) = planned(&service);
        assert!(commands[0].contains(command), "{kind}: {commands:?}");
        assert!(needs_tool, "{kind}");
    }

    update!(service {
        build_type: Some("STATIC")
    })
    .await?;
    let (commands, needs_tool, port) = planned(&service);
    assert!(commands[0].contains("Dockerfile.openoxide"));
    assert!(!commands[0].contains("abc123"));
    assert!(!needs_tool);
    assert_eq!(port, 80);

    Ok(())
}

#[laravel::test]
async fn unknown_builders_and_escaping_paths_are_refused(_app: Application) -> laravel::Result<()> {
    let mut service = app_service().await?;

    update!(service {
        build_type: Some("MAGIC")
    })
    .await?;
    assert!(plan_deploy(&service, "", 1).is_err());

    update!(service {
        build_type: Some("NIXPACKS"),
        build_path: Some("../other"),
    })
    .await?;
    assert!(plan_deploy(&service, "", 1).is_err());

    Ok(())
}

#[laravel::test]
async fn custom_commands_reach_the_builder_or_the_container(_app: Application) -> laravel::Result<()> {
    let mut service = app_service().await?;
    update!(service {
        build_type: Some("NIXPACKS"),
        build_command: Some("npm run build"),
        start_command: Some("node 'my server.js'"),
    })
    .await?;
    let (commands, _, _) = planned(&service);
    assert!(commands[0].contains("--build-cmd npm run build --start-cmd node 'my server.js'"));

    for (kind, entrypoint, expected) in [
        ("DOCKERFILE", None, vec!["node", "my server.js"]),
        ("PAKETO", Some("launcher"), vec!["--", "node", "my server.js"]),
    ] {
        update!(service { build_type: Some(kind) }).await?;
        let Ok(DeployPlan::App { container, notes, .. }) = plan_deploy(&service, "", 1) else {
            panic!("expected an app plan");
        };
        assert_eq!(container.entrypoint, entrypoint, "{kind}");
        assert_eq!(container.command, expected, "{kind}");
        assert_eq!(notes.len(), 1, "{kind}");
    }

    update!(service {
        build_type: Some("DOCKERFILE"),
        start_command: Some("migrate && serve"),
    })
    .await?;
    assert!(plan_deploy(&service, "", 1).is_err());

    Ok(())
}

#[laravel::test]
async fn an_application_with_a_docker_image_source_runs_the_image(_app: Application) -> laravel::Result<()> {
    let mut service = app_service().await?;
    update!(service {
        source_type: Some("DOCKER"),
        image: Some("nginx:alpine"),
        port: 8080,
    })
    .await?;

    let Ok(DeployPlan::Image { container }) = plan_deploy(&service, "A=1", 3) else {
        panic!("expected an image plan");
    };

    assert_eq!(container.image, "nginx:alpine");
    assert_eq!((container.publish.host, container.publish.container), (8080, 8080));
    assert_eq!(container.publish.host_ip, Some("127.0.0.1"));
    assert_eq!(container.env.get("A").map(String::as_str), Some("1"));

    Ok(())
}

#[laravel::test]
async fn nixpacks_builds_take_the_install_build_and_start_commands(_app: Application) -> laravel::Result<()> {
    let mut service = app_service().await?;
    update!(service {
        build_type: Some("NIXPACKS"),
        install_command: Some("npm ci"),
        build_command: Some("npm run build"),
        start_command: Some("npm start"),
    })
    .await?;

    let (commands, _, _) = planned(&service);
    assert!(commands[0].contains("--install-cmd npm ci"), "{commands:?}");
    assert!(commands[0].contains("--build-cmd npm run build"), "{commands:?}");
    assert!(commands[0].contains("--start-cmd npm start"), "{commands:?}");

    Ok(())
}

#[laravel::test]
async fn static_builds_copy_the_publish_directory(_app: Application) -> laravel::Result<()> {
    let mut service = app_service().await?;
    update!(service {
        build_type: Some("STATIC"),
        publish_directory: Some("dist"),
    })
    .await?;

    let Ok(DeployPlan::App { build, .. }) = plan_deploy(&service, "", 1) else {
        panic!("expected an app plan");
    };
    assert!(build.files.iter().any(|(_, content)| content.contains("COPY dist .")));

    Ok(())
}

#[laravel::test]
async fn built_applications_only_publish_on_loopback_behind_traefik(_app: Application) -> laravel::Result<()> {
    let service = app_service().await?;

    let Ok(DeployPlan::App { container, .. }) = plan_deploy(&service, "", 7) else {
        panic!("expected an app plan");
    };

    assert_eq!(container.publish.host_ip, Some("127.0.0.1"));
    Ok(())
}
