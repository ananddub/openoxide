use app::actions::log_cleanup;
use app::actions::schedules::finish_runs;
use app::jobs::deploy_log::DeployLog;
use app::jobs::{PruneDeployments, PruneOrphanLogs, PruneScheduleRuns};
use app::models::{Deployment, DeploymentStatus, Project, Schedule, ScheduleRunRecord, ScheduleStatus, Service, User};
use app::services::log_files::{self, LogKind};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

async fn service_for(email: &str) -> laravel::Result<(User, Service)> {
    let user = create!(User {
        name: "Logger",
        email: email,
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "p",
        slug: format!("p-{}", user.id),
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
    })
    .await?;
    Ok((user, service))
}

async fn exists(path: &str) -> bool {
    log_files::resolve(path).is_some_and(|file| file.exists())
}

#[laravel::test]
async fn paths_cannot_leave_the_log_root(_app: Application) -> laravel::Result<()> {
    for path in ["../secret.log", "/etc/passwd", "deployments/../../x.log", "", "./a.log"] {
        assert!(log_files::resolve(path).is_none(), "{path:?} resolved");
        assert!(log_files::write(path, "x").await.is_err(), "{path:?} was written");
        assert_eq!(log_files::read(Some(path)).await, "");
    }
    assert!(log_files::resolve("deployments/1.log").is_some());

    Ok(())
}

#[laravel::test]
async fn logs_are_written_appended_read_in_parts_and_deleted(_app: Application) -> laravel::Result<()> {
    let path = LogKind::AgentCommand.path(9001);
    assert_eq!(path, "agent-commands/9001.log");
    assert_eq!(log_files::read(Some(&path)).await, "");

    log_files::write(&path, "héllo\n").await?;
    log_files::append(&path, "wörld\n").await?;
    assert_eq!(log_files::read(Some(&path)).await, "héllo\nwörld\n");

    let (rest, size) = log_files::read_from(Some(&path), "héllo\n".len()).await;
    assert_eq!((rest.as_str(), size), ("wörld\n", "héllo\nwörld\n".len()));
    // An offset inside a character moves on to the next one instead of splitting it.
    let (rest, _) = log_files::read_from(Some(&path), 2).await;
    assert!(rest.starts_with("llo"), "{rest:?}");
    assert_eq!(log_files::read_from(Some(&path), 10_000).await, (String::new(), size));

    assert_eq!(log_files::tail(Some(&path), 5).await, "rld\n");
    assert_eq!(log_files::tail(Some(&path), 1000).await, "héllo\nwörld\n");

    log_files::delete(Some(&path)).await;
    assert!(!exists(&path).await);
    log_files::delete(Some(&path)).await;

    Ok(())
}

#[laravel::test]
async fn a_deployment_keeps_its_log_in_a_file_and_only_the_path_in_the_row(app: Application) -> laravel::Result<()> {
    let (user, service) = service_for("running@example.com").await?;
    let mut deployment = create!(Deployment { service_id: service.id }).await?;
    update!(deployment {
        status: DeploymentStatus::Running,
    })
    .await?;

    let mut log = DeployLog::new(deployment.id, Vec::new());
    log.step("Building").await;
    log.output("done");
    log.flush().await;

    let saved = Deployment::query().find_or_fail(deployment.id).await?;
    let path = format!("deployments/{}.log", deployment.id);
    assert_eq!(saved.log_path.as_deref(), Some(path.as_str()));
    assert_eq!(log_files::read(Some(&path)).await, "==> Building\ndone\n");

    app.get(format!("/deployments/{}/logs?from=4", deployment.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("text", "Building\ndone\n")
        .assert_json_path("offset", "==> Building\ndone\n".len());

    Ok(())
}

#[laravel::test]
async fn deleting_a_deployment_removes_its_log_file(app: Application) -> laravel::Result<()> {
    let (user, service) = service_for("delete@example.com").await?;
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Failed,
    })
    .await?;
    let path = LogKind::Deployment.path(deployment.id);
    log_files::write(&path, "boom\n").await?;
    update!(Deployment::query().filter(Deployment::id.eq(deployment.id)) { log_path: Some(path.as_str()) }).await?;

    app.delete(format!("/deployments/{}", deployment.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert!(Deployment::find(deployment.id).await?.is_none());
    assert!(!exists(&path).await);

    Ok(())
}

#[laravel::test]
async fn deleting_a_service_removes_its_log_files(_app: Application) -> laravel::Result<()> {
    let (_user, service) = service_for("service@example.com").await?;
    let deployment = create!(Deployment {
        service_id: service.id,
        status: DeploymentStatus::Succeeded,
    })
    .await?;
    let path = LogKind::Deployment.path(deployment.id);
    log_files::write(&path, "ok\n").await?;
    update!(Deployment::query().filter(Deployment::id.eq(deployment.id)) { log_path: Some(path.as_str()) }).await?;

    app::actions::services::delete(service, false).await?.expect("deleted");

    assert!(Deployment::find(deployment.id).await?.is_none());
    assert!(!exists(&path).await);

    Ok(())
}

#[laravel::test]
async fn pruning_old_deployments_removes_their_log_files(app: Application) -> laravel::Result<()> {
    let (_user, service) = service_for("prune@example.com").await?;
    let long_ago: Timestamp = (laravel::now() - (100 * 24).hours()).into();
    let mut paths = Vec::new();
    for _ in 0..2 {
        let deployment = create!(Deployment {
            service_id: service.id,
            status: DeploymentStatus::Succeeded,
        })
        .await?;
        let path = LogKind::Deployment.path(deployment.id);
        log_files::write(&path, "old\n").await?;
        update!(Deployment::query().filter(Deployment::id.eq(deployment.id)) {
            log_path: Some(path.as_str()),
            created_at: long_ago,
        })
        .await?;
        paths.push(path);
    }

    app.job(PruneDeployments).await.assert_succeeded();

    // The service's newest deployment stays, with its log.
    assert!(!exists(&paths[0]).await);
    assert!(exists(&paths[1]).await);

    Ok(())
}

#[laravel::test]
async fn schedule_runs_write_a_file_and_pruning_removes_it(app: Application) -> laravel::Result<()> {
    let (user, service) = service_for("schedule@example.com").await?;
    let schedule = create!(Schedule {
        user_id: user.id,
        service_id: Some(service.id),
        name: "nightly",
        cron_expression: "0 0 * * *",
        command: "echo hi",
    })
    .await?;
    let run = create!(ScheduleRunRecord {
        schedule_id: schedule.id,
        run_id: "run-1",
        status: ScheduleStatus::Running,
    })
    .await?;

    finish_runs(vec![run.clone()], ScheduleStatus::Succeeded, Some(0), "hi\n").await?;

    let saved = ScheduleRunRecord::query().find_or_fail(run.id).await?;
    let path = format!("schedule-runs/{}.log", run.id);
    assert_eq!(saved.log_path.as_deref(), Some(path.as_str()));
    assert_eq!(saved.output().await, "hi\n");
    assert_eq!(saved.status, ScheduleStatus::Succeeded);

    let long_ago: Timestamp = (laravel::now() - (100 * 24).hours()).into();
    update!(ScheduleRunRecord::query() { created_at: long_ago }).await?;
    app.job(PruneScheduleRuns).await.assert_succeeded();

    assert!(ScheduleRunRecord::find(run.id).await?.is_none());
    assert!(!exists(&path).await);

    Ok(())
}

#[laravel::test]
async fn orphan_logs_are_swept_but_live_ones_stay(app: Application) -> laravel::Result<()> {
    let (_user, service) = service_for("orphan@example.com").await?;
    let deployment = create!(Deployment { service_id: service.id }).await?;
    let kept = LogKind::Deployment.path(deployment.id);
    let orphan = LogKind::Deployment.path(deployment.id + 500);
    log_files::write(&kept, "live\n").await?;
    log_files::write(&orphan, "gone\n").await?;
    let stray = LogKind::BackupRun.path(777);
    log_files::write(&stray, "gone\n").await?;

    app.job(PruneOrphanLogs).await.assert_succeeded();

    assert!(exists(&kept).await);
    assert!(!exists(&orphan).await);
    assert!(!exists(&stray).await);
    log_cleanup::remove(vec![kept]).await;

    Ok(())
}
