use laravel::Application;

use app::jobs::{DeployService, SyncAccessLogs};

#[laravel::test]
async fn deploys_run_on_their_own_queue_apart_from_periodic_jobs(_app: Application) -> laravel::Result<()> {
    let queue = laravel::queue::fake();

    DeployService { deployment_id: 1 }.dispatch().await?;
    SyncAccessLogs { server_id: 1 }.dispatch().await?;

    queue.assert_pushed_where::<DeployService>(|job| job.queue() == "deploys");
    queue.assert_pushed_where::<SyncAccessLogs>(|job| job.queue() != "deploys");
    Ok(())
}
