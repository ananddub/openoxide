use std::time::Duration;

use app::jobs::deploy_log::DeployLog;
use app::services::deploy::follow_until_idle;
use laravel::testing::prelude::*;
use os::exec::{ExecError, ExecExitStatus, ExecResult, ExecStreamEvent};

#[laravel::test]
async fn a_command_that_goes_quiet_is_stopped_instead_of_holding_the_deployment(_app: Application) {
    let mut log = DeployLog::new(1, Vec::new());

    let result = tokio::time::timeout(
        Duration::from_secs(10),
        follow_until_idle(&mut log, Duration::from_millis(300), |sender| async move {
            let _ = sender
                .send(ExecStreamEvent::Stderr(b"Cloning into 'app'...\n".to_vec()))
                .await;
            std::future::pending::<ExecResult<ExecExitStatus>>().await
        }),
    )
    .await
    .expect("the stalled command was never stopped");

    assert!(matches!(result, Err(ExecError::Timeout { .. })), "{result:?}");
}

#[laravel::test]
async fn a_command_that_keeps_printing_is_not_cut_off(_app: Application) {
    let mut log = DeployLog::new(1, Vec::new());

    let result = follow_until_idle(&mut log, Duration::from_millis(400), |sender| async move {
        for _ in 0..4 {
            let _ = sender
                .send(ExecStreamEvent::Stderr(b"Receiving objects\n".to_vec()))
                .await;
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        Ok(ExecExitStatus::Agent(0))
    })
    .await;

    assert!(result.is_ok(), "{result:?}");
}
