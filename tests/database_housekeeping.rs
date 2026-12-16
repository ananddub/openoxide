use app::jobs::{OptimizeDatabase, PruneQueueTables, PruneScheduleRuns};
use app::models::{Schedule, ScheduleRunRecord, ScheduleScope, ScheduleStatus, User};
use laravel::db::{self, col, values};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

#[laravel::test]
async fn old_finished_schedule_runs_are_pruned(app: Application) -> laravel::Result<()> {
    let user = create!(User {
        name: "Operator",
        email: "runs@example.com",
        password: "password123",
    })
    .await?;
    let schedule = create!(Schedule {
        user_id: user.id,
        scope: ScheduleScope::Panel,
        server_id: None::<u64>,
        name: "nightly",
        cron_expression: "0 0 * * *",
        command: "true",
        script: None::<String>,
        enabled: false,
    })
    .await?;
    let long_ago: Timestamp = (laravel::now() - (60 * 24).hours()).into();
    for (run_id, finished_at) in [("old", Some(long_ago)), ("new", Some(laravel::now().into()))] {
        let mut run = create!(ScheduleRunRecord {
            schedule_id: schedule.id,
            run_id: run_id,
            status: ScheduleStatus::Succeeded,
            finished_at: finished_at,
        })
        .await?;
        update!(run {
            created_at: if run_id == "old" { long_ago } else { run.created_at }
        })
        .await?;
    }

    app.job(PruneScheduleRuns).await.assert_succeeded();

    let left: Vec<String> = ScheduleRunRecord::query()
        .get()
        .await?
        .into_iter()
        .map(|run| run.run_id)
        .collect();
    assert_eq!(left, ["new"]);
    Ok(())
}

#[laravel::test]
async fn expired_cache_locks_are_pruned(app: Application) -> laravel::Result<()> {
    let past: Timestamp = (laravel::now() - 1.hours()).into();
    let future: Timestamp = (laravel::now() + 1.hours()).into();
    for (key, expiration) in [("old", past), ("live", future)] {
        db::table("cache_locks")
            .insert(values! { key: key, owner: "o", expiration: expiration })
            .await?;
    }

    app.job(PruneQueueTables).await.assert_succeeded();

    let keys: Vec<String> = db::table("cache_locks").pluck(col("key")).await?;
    assert_eq!(keys, ["live"]);
    Ok(())
}

#[laravel::test]
async fn optimizing_the_database_succeeds(app: Application) -> laravel::Result<()> {
    app.job(OptimizeDatabase).await.assert_succeeded();
    Ok(())
}
