use app::jobs::deploy_log::DeployLog;
use app::models::{Deployment, DeploymentStatus, Project, Server, Service, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

async fn running_deployment(owner: &User) -> laravel::Result<Deployment> {
    let server = create!(Server {
        user_id: owner.id,
        name: "node",
        host: "10.0.0.9",
    })
    .await?;
    let project = create!(Project {
        user_id: owner.id,
        name: "shop",
        slug: "shop",
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        server_id: Some(server.id),
        name: "web",
    })
    .await?;
    create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Running,
    })
    .await
}

async fn saved_logs(deployment: &Deployment) -> laravel::Result<String> {
    let saved = Deployment::query().find_or_fail(deployment.id).await?;
    Ok(saved.logs.unwrap_or_default())
}

#[laravel::test]
async fn live_output_is_saved_while_the_command_is_still_running(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let deployment = running_deployment(&owner).await?;

    let mut log = DeployLog::new(deployment.id, vec![]).for_user(owner.id);
    log.step("Building image").await;

    // A build that has printed a lot but not exited: nothing calls `flush`.
    let line = format!("{}\n", "#5 compiling ".repeat(40));
    for _ in 0..10 {
        log.output_live(&line).await;
    }
    let mid_command = saved_logs(&deployment).await?;
    assert!(mid_command.starts_with("==> Building image\n"));
    assert!(
        mid_command.matches("#5 compiling").count() >= 8,
        "output only reached the database at exit"
    );

    Ok(())
}

#[laravel::test]
async fn a_quiet_command_still_saves_a_short_line_after_the_flush_interval(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let deployment = running_deployment(&owner).await?;

    let mut log = DeployLog::new(deployment.id, vec![]);
    log.output_live("Cloning into 'app'...\n").await;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    log.output_live("Receiving objects: 50%\n").await;

    let saved = saved_logs(&deployment).await?;
    assert_eq!(saved, "Cloning into 'app'...\nReceiving objects: 50%\n");

    Ok(())
}

#[laravel::test]
async fn log_only_saves_do_not_invalidate_the_dashboard_but_status_changes_do(
    _app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let mut deployment = running_deployment(&owner).await?;
    let broadcasts = laravel::broadcast::fake();

    let mut log = DeployLog::new(deployment.id, vec![]).for_user(owner.id);
    log.step("Building").await;
    log.flush().await;
    assert!(broadcasts.broadcast_named("dashboard.invalidated").is_empty());

    update!(deployment {
        status: DeploymentStatus::Succeeded
    })
    .await?;
    assert!(!broadcasts.broadcast_named("dashboard.invalidated").is_empty());

    Ok(())
}
