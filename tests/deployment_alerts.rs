use app::services::notifications::deployment_alert_body;
use laravel::testing::prelude::*;

#[laravel::test]
async fn failed_build_alerts_keep_only_the_tail_and_link_to_the_logs(_app: Application) -> laravel::Result<()> {
    let log: String = (1..=300)
        .map(|n| format!("#{n} pip install package-{n} ... downloading wheel\n"))
        .chain(["ERROR: Could not build wheels for numpy\n".to_string()])
        .collect();

    let body = deployment_alert_body(&log, 42);

    assert!(body.len() < 600, "alert was {} bytes", body.len());
    assert!(body.starts_with('…'));
    assert!(body.contains("ERROR: Could not build wheels for numpy"));
    assert!(!body.contains("#1 pip install package-1 "));
    assert!(body.ends_with("/deployments/42"));
    Ok(())
}

#[laravel::test]
async fn short_summaries_are_sent_whole(_app: Application) -> laravel::Result<()> {
    let body = deployment_alert_body("Build failed: exit code 1", 7);

    assert!(body.starts_with("Build failed: exit code 1\n\nFull logs: "));
    assert!(!body.starts_with('…'));
    Ok(())
}
