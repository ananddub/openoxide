use app::jobs::{PruneAuditLogs, PruneDeployments};
use app::models::{AuditLog, Deployment, DeploymentStatus, Project, Service, User};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

#[laravel::test]
async fn old_history_is_pruned_but_active_and_newest_deployments_stay(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Operator",
        email: "retention@example.com",
        password: "password123",
    })
    .await?;
    let project = create!(Project {
        user_id: user.id,
        name: "retention",
        slug: "retention",
        description: None::<String>,
    })
    .await?;
    let service = create!(Service {
        project_id: project.id,
        name: "web",
    })
    .await?;
    let long_ago: Timestamp = (laravel::now() - (100 * 24).hours()).into();

    let mut ids = Vec::new();
    for status in [
        DeploymentStatus::Succeeded,
        DeploymentStatus::Running,
        DeploymentStatus::Failed,
    ] {
        let mut deployment = create!(Deployment { service_id: service.id }).await?;
        update!(deployment {
            status: status,
            created_at: long_ago,
        })
        .await?;
        ids.push(deployment.id);
    }

    AuditLog::record(&user, "old", "settings", "service", None, None).await;
    update!(AuditLog::query() { created_at: long_ago }).await?;
    AuditLog::record(&user, "new", "settings", "service", None, None).await;

    app.job(PruneDeployments).await.assert_succeeded();
    app.job(PruneAuditLogs).await.assert_succeeded();

    let mut left: Vec<u64> = Deployment::query().get().await?.iter().map(|d| d.id).collect();
    left.sort_unstable();
    assert_eq!(left, ids[1..]);
    let actions: Vec<String> = AuditLog::query()
        .get()
        .await?
        .iter()
        .map(|log| log.action.clone())
        .collect();
    assert_eq!(actions, ["new"]);

    Ok(())
}
